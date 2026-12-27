//! Bounded bulk credits leave room for control/cookie replies in the existing
//! writer queue. No extra thread, large control frame or unbounded batch buffer.
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const BULK_CREDITS: usize = 8;
const PERMIT_CHECK_INTERVAL: Duration = Duration::from_millis(1);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BulkError {
    Obsolete,
    Closed,
    Deadline,
    Poisoned,
}
impl From<BulkError> for String {
    fn from(error: BulkError) -> Self {
        match error {
            BulkError::Obsolete => "obsolete resource transfer",
            BulkError::Closed => "worker input closed",
            BulkError::Deadline => "resource transfer deadline exceeded",
            BulkError::Poisoned => "worker input lock poisoned",
        }
        .into()
    }
}

#[derive(Default)]
struct State {
    leased: usize,
    closed: bool,
}
#[derive(Default)]
struct Flow {
    state: Mutex<State>,
    changed: Condvar,
}

pub(crate) struct Frame {
    pub bytes: Vec<u8>,
    credit: Option<Arc<Flow>>,
}
impl Drop for Frame {
    fn drop(&mut self) {
        if let Some(flow) = &self.credit {
            let mut state = flow.state.lock().unwrap_or_else(|p| p.into_inner());
            state.leased -= 1;
            flow.changed.notify_all();
        }
    }
}
#[derive(Clone)]
pub(crate) struct Sender {
    queue: mpsc::SyncSender<Frame>,
    flow: Arc<Flow>,
}
pub(crate) struct Receiver {
    queue: mpsc::Receiver<Frame>,
    flow: Arc<Flow>,
}

pub(crate) fn channel(capacity: usize) -> (Sender, Receiver) {
    let (sender, receiver) = mpsc::sync_channel(capacity);
    let flow = Arc::new(Flow::default());
    (
        Sender {
            queue: sender,
            flow: flow.clone(),
        },
        Receiver {
            queue: receiver,
            flow,
        },
    )
}
impl Receiver {
    pub(crate) fn recv(&self) -> Result<Frame, mpsc::RecvError> {
        let frame = self.queue.recv()?;
        // Taking a frame frees a queue slot. Its bulk credit, if any, remains
        // leased until the writer has finished with the bytes.
        let _state = self.flow.state.lock().unwrap_or_else(|p| p.into_inner());
        self.flow.changed.notify_all();
        Ok(frame)
    }
}
impl Drop for Receiver {
    fn drop(&mut self) {
        let mut state = self.flow.state.lock().unwrap_or_else(|p| p.into_inner());
        state.closed = true;
        self.flow.changed.notify_all();
    }
}
impl Sender {
    pub fn try_send(&self, bytes: Vec<u8>) -> Result<(), String> {
        self.queue
            .try_send(Frame {
                bytes,
                credit: None,
            })
            .map_err(|_| "worker input unavailable".into())
    }
    pub fn bulk(
        &self,
        mut bytes: Vec<u8>,
        deadline: Instant,
        active: Option<&AtomicBool>,
    ) -> Result<(), BulkError> {
        let mut state = self.flow.state.lock().map_err(|_| BulkError::Poisoned)?;
        loop {
            if active.is_some_and(|a| !a.load(Ordering::Relaxed)) {
                return Err(BulkError::Obsolete);
            }
            if state.closed {
                return Err(BulkError::Closed);
            }
            if Instant::now() >= deadline {
                return Err(BulkError::Deadline);
            }
            if state.leased < BULK_CREDITS {
                state.leased += 1;
                let frame = Frame {
                    bytes,
                    credit: Some(self.flow.clone()),
                };
                let (mut frame, closed) = match self.queue.try_send(frame) {
                    Ok(()) => return Ok(()),
                    Err(mpsc::TrySendError::Disconnected(frame)) => (frame, true),
                    Err(mpsc::TrySendError::Full(frame)) => (frame, false),
                };
                // The queue never accepted the frame. Return its credit while
                // the lock is held and disarm its destructor before dropping it.
                state.leased -= 1;
                frame.credit = None;
                if closed {
                    return Err(BulkError::Closed);
                }
                bytes = std::mem::take(&mut frame.bytes);
            }
            // Queue slots, returned credits and receiver shutdown all wake the
            // same wait. An external resource permit can also be revoked while
            // the queue is idle, so those waits retain a short recheck interval.
            let remaining = deadline.saturating_duration_since(Instant::now());
            let wait = if active.is_some() {
                remaining.min(PERMIT_CHECK_INTERVAL)
            } else {
                remaining
            };
            (state, _) = self
                .flow
                .changed
                .wait_timeout(state, wait)
                .map_err(|_| BulkError::Poisoned)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leased_bulk_frames_leave_control_headroom_until_the_writer_drops_them() {
        let (tx, rx) = channel(16);
        let deadline = Instant::now() + Duration::from_secs(1);
        for _ in 0..BULK_CREDITS {
            tx.bulk(vec![1], deadline, None).unwrap();
        }
        let held = rx.recv().unwrap();
        assert!(
            tx.bulk(vec![2], Instant::now() + Duration::from_millis(5), None)
                .is_err()
        );
        tx.try_send(vec![9]).unwrap();
        drop(held);
        tx.bulk(vec![3], deadline, None).unwrap();
        assert_eq!(tx.flow.state.lock().unwrap().leased, BULK_CREDITS);
        drop(rx);
        assert_eq!(tx.flow.state.lock().unwrap().leased, 0);
    }
    #[test]
    fn disconnected_deadline_and_cancelled_sends_do_not_leak_credits() {
        let (tx, rx) = channel(1);
        let active = AtomicBool::new(false);
        assert!(
            tx.bulk(
                vec![],
                Instant::now() + Duration::from_secs(1),
                Some(&active)
            )
            .is_err()
        );
        assert!(tx.bulk(vec![], Instant::now(), None).is_err());
        drop(rx);
        assert!(
            tx.bulk(vec![], Instant::now() + Duration::from_secs(1), None)
                .is_err()
        );
        assert_eq!(tx.flow.state.lock().unwrap().leased, 0);
    }
    #[test]
    fn blocked_bulk_notices_queue_space_and_receiver_shutdown() {
        for closed in [false, true] {
            let (tx, rx) = channel(1);
            tx.try_send(vec![1]).unwrap();
            let sender = tx.clone();
            let (entered, start) = mpsc::sync_channel(0);
            let (finished, result) = mpsc::sync_channel(1);
            let waiter = std::thread::spawn(move || {
                entered.send(()).unwrap();
                finished
                    .send(sender.bulk(vec![2], Instant::now() + Duration::from_secs(2), None))
                    .unwrap();
            });
            start.recv_timeout(Duration::from_secs(1)).unwrap();
            assert!(matches!(
                result.recv_timeout(Duration::from_millis(20)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            if closed {
                drop(rx);
                assert_eq!(
                    result.recv_timeout(Duration::from_secs(1)).unwrap(),
                    Err(BulkError::Closed)
                );
            } else {
                let control = rx.recv().unwrap();
                // A queue slot opens when the writer receives a control,
                // independently of when it releases that frame.
                result
                    .recv_timeout(Duration::from_secs(1))
                    .unwrap()
                    .unwrap();
                let bulk = rx.recv().unwrap();
                assert_eq!(control.bytes, [1]);
                assert_eq!(bulk.bytes, [2]);
            }
            waiter.join().unwrap();
            assert_eq!(tx.flow.state.lock().unwrap().leased, 0);
        }
    }

    #[test]
    fn revoked_permit_disarms_a_wait_for_busy_credits() {
        let (tx, rx) = channel(16);
        let permit = Arc::new(AtomicBool::new(true));
        let deadline = Instant::now() + Duration::from_secs(2);
        for _ in 0..BULK_CREDITS {
            tx.bulk(vec![1], deadline, None).unwrap();
        }
        let (entered, start) = mpsc::sync_channel(0);
        let (finished, result) = mpsc::sync_channel(1);
        let sender = tx.clone();
        let active = permit.clone();
        let waiter = std::thread::spawn(move || {
            entered.send(()).unwrap();
            finished
                .send(sender.bulk(vec![2], deadline, Some(&active)))
                .unwrap();
        });
        start.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(matches!(
            result.recv_timeout(Duration::from_millis(20)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        permit.store(false, Ordering::Relaxed);
        assert_eq!(
            result.recv_timeout(Duration::from_secs(1)).unwrap(),
            Err(BulkError::Obsolete)
        );
        assert_eq!(tx.flow.state.lock().unwrap().leased, BULK_CREDITS);
        waiter.join().unwrap();
        drop(rx);
        assert_eq!(tx.flow.state.lock().unwrap().leased, 0);
    }

    #[test]
    fn full_queue_retries_releasing_credits_and_expires() {
        let (tx, _rx) = channel(1);
        tx.try_send(vec![0]).unwrap();
        assert!(
            tx.bulk(vec![1], Instant::now() + Duration::from_millis(5), None)
                .is_err()
        );
        assert_eq!(tx.flow.state.lock().unwrap().leased, 0);
    }
}
