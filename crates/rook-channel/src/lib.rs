//! Bounded worker input with an optional, finite precise timer wait.
//! Ordinary/background receives keep the standard channel's blocking behavior.
use std::{
    fmt, io,
    sync::{Arc, Mutex, MutexGuard, mpsc},
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos;

pub const MAX_CAPACITY: usize = 512;
pub const MAX_PRECISE_WAIT: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub enum Error {
    Timeout,
    Disconnected,
    Native(io::Error),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => f.write_str("worker input wait timed out"),
            Self::Disconnected => f.write_str("worker input disconnected"),
            Self::Native(e) => write!(f, "worker input wake failed: {e}"),
        }
    }
}
impl std::error::Error for Error {}

#[derive(Default)]
struct State {
    #[cfg(target_os = "macos")]
    active: bool,
    failed: bool,
}
impl State {
    fn check(&self) -> Result<(), Error> {
        if self.failed {
            Err(Error::Native(io::Error::other("worker wake unavailable")))
        } else {
            Ok(())
        }
    }
}
struct Shared {
    state: Mutex<State>,
    #[cfg(target_os = "macos")]
    queue: macos::Queue,
}
impl Shared {
    fn lock(&self) -> Result<MutexGuard<'_, State>, Error> {
        self.state
            .lock()
            .map_err(|_| Error::Native(io::Error::other("worker wake lock poisoned")))
    }
    fn check(&self) -> Result<(), Error> {
        self.lock()?.check()
    }
    fn notify(&self) -> Result<(), Error> {
        let state = self.lock()?;
        state.check()?;
        #[cfg(target_os = "macos")]
        {
            let mut state = state;
            if state.active
                && let Err(error) = self.queue.notify()
            {
                state.failed = true;
                return Err(Error::Native(error));
            }
        }
        Ok(())
    }
}

pub struct Sender<T> {
    sender: Option<mpsc::SyncSender<T>>,
    shared: Arc<Shared>,
}
impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            shared: self.shared.clone(),
        }
    }
}
impl<T> Sender<T> {
    pub fn send(&self, value: T) -> Result<(), Error> {
        self.shared.check()?;
        self.sender
            .as_ref()
            .ok_or(Error::Disconnected)?
            .send(value)
            .map_err(|_| Error::Disconnected)?;
        // Enqueue before taking the wake lock, never while holding it. If the
        // receiver takes that lock later, the completed send happens-before its
        // queue check. Otherwise active=true makes this sender notify it. The
        // shared lock avoids depending on independent atomic/queue internals.
        self.shared.notify()
    }
}
impl Sender<()> {
    /// Latch one wake without blocking if a wake is already queued.
    pub fn notify(&self) -> Result<(), Error> {
        match self
            .sender
            .as_ref()
            .ok_or(Error::Disconnected)?
            .try_send(())
        {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => self.shared.notify(),
            Err(mpsc::TrySendError::Disconnected(())) => Err(Error::Disconnected),
        }
    }
}
impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        drop(self.sender.take());
        // Disconnect also wakes a precise receiver. A notification error is
        // sticky; its already-armed <=2s timer bounds the next failure check.
        let _ = self.shared.notify();
    }
}

pub struct Receiver<T> {
    receiver: mpsc::Receiver<T>,
    shared: Arc<Shared>,
}
#[cfg(target_os = "macos")]
struct Active<'a>(&'a Shared);
#[cfg(target_os = "macos")]
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .active = false;
    }
}

pub fn channel<T>(capacity: usize) -> io::Result<(Sender<T>, Receiver<T>)> {
    if !(1..=MAX_CAPACITY).contains(&capacity) {
        return Err(io::Error::other("worker input capacity must be1..512"));
    }
    let shared = Arc::new(Shared {
        state: Mutex::new(State::default()),
        #[cfg(target_os = "macos")]
        queue: macos::Queue::new()?,
    });
    let (sender, receiver) = mpsc::sync_channel(capacity);
    Ok((
        Sender {
            sender: Some(sender),
            shared: shared.clone(),
        },
        Receiver { receiver, shared },
    ))
}
impl<T> Receiver<T> {
    pub fn recv(&self) -> Result<T, Error> {
        self.shared.check()?;
        let result = self.receiver.recv().map_err(|_| Error::Disconnected);
        self.shared.check()?;
        result
    }
    pub fn recv_timeout(&self, delay: Duration, precise: bool) -> Result<T, Error> {
        if precise {
            if delay > MAX_PRECISE_WAIT {
                return Err(Error::Native(io::Error::other("precise wait exceeds2s")));
            }
            return self.recv_precise_until(Instant::now() + delay);
        }
        self.shared.check()?;
        let result = self
            .receiver
            .recv_timeout(delay)
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => Error::Timeout,
                mpsc::RecvTimeoutError::Disconnected => Error::Disconnected,
            });
        self.shared.check()?;
        result
    }

    /// Wait using the caller's monotonic deadline through native wake registration.
    pub fn recv_precise_until(&self, deadline: Instant) -> Result<T, Error> {
        self.shared.check()?;
        if deadline.saturating_duration_since(Instant::now()) > MAX_PRECISE_WAIT {
            return Err(Error::Native(io::Error::other("precise wait exceeds2s")));
        }
        #[cfg(target_os = "macos")]
        {
            self.shared.lock()?.active = true;
            let _active = Active(&self.shared);
            loop {
                let ready = {
                    let state = self.shared.lock()?;
                    state.check()?;
                    self.receiver.try_recv()
                };
                match ready {
                    Ok(value) => return Ok(value),
                    Err(mpsc::TryRecvError::Disconnected) => return Err(Error::Disconnected),
                    Err(mpsc::TryRecvError::Empty) => {}
                }
                if Instant::now() >= deadline {
                    return Err(Error::Timeout);
                }
                // Native wake events coalesce; the bounded Rust queue owns all
                // data and FIFO. Recheck it and the monotonic deadline on every
                // wake. Signals/stale events cannot produce an early timeout.
                if let Err(error) = self.shared.queue.wait(deadline) {
                    self.shared
                        .state
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .failed = true;
                    return Err(Error::Native(error));
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        self.recv_timeout(deadline.saturating_duration_since(Instant::now()), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Instant};

    #[test]
    fn notifications_coalesce_without_blocking_the_sender() {
        let (sender, receiver) = channel(1).unwrap();
        sender.notify().unwrap();
        sender.notify().unwrap();
        receiver.recv().unwrap();
        assert!(matches!(
            receiver.recv_timeout(Duration::ZERO, true),
            Err(Error::Timeout)
        ));
        drop(receiver);
        assert!(matches!(sender.notify(), Err(Error::Disconnected)));
    }

    #[test]
    fn capacity_and_finite_precision_are_bounded() {
        assert!(channel::<u32>(0).is_err());
        assert!(channel::<u32>(MAX_CAPACITY + 1).is_err());
        let (_sender, receiver) = channel::<u32>(1).unwrap();
        assert!(matches!(
            receiver.recv_timeout(MAX_PRECISE_WAIT + Duration::from_nanos(1), true),
            Err(Error::Native(_))
        ));
        #[cfg(target_os = "macos")]
        assert!(!receiver.shared.state.lock().unwrap().active);
    }

    #[test]
    fn buffered_fifo_precedes_zero_deadline_and_disconnect() {
        let (sender, receiver) = channel(2).unwrap();
        sender.send(1).unwrap();
        sender.send(2).unwrap();
        drop(sender);
        assert_eq!(receiver.recv_timeout(Duration::ZERO, true).unwrap(), 1);
        assert_eq!(receiver.recv_timeout(Duration::ZERO, false).unwrap(), 2);
        assert!(matches!(receiver.recv(), Err(Error::Disconnected)));
    }

    #[test]
    fn precision_timeout_does_not_fire_before_monotonic_deadline() {
        let (_sender, receiver) = channel::<u32>(1).unwrap();
        let delay = Duration::from_millis(10);
        let begin = Instant::now();
        assert!(matches!(
            receiver.recv_timeout(delay, true),
            Err(Error::Timeout)
        ));
        assert!(begin.elapsed() >= delay);
    }

    #[test]
    fn precise_wait_accepts_elapsed_absolute_deadlines() {
        let (sender, receiver) = channel(1).unwrap();
        let elapsed = Instant::now() - Duration::from_secs(1);
        sender.send(4).unwrap();
        assert_eq!(receiver.recv_precise_until(elapsed).unwrap(), 4);
        assert!(matches!(
            receiver.recv_precise_until(elapsed),
            Err(Error::Timeout)
        ));
    }

    #[cfg(target_os = "macos")]
    fn active(shared: &Shared) {
        let deadline = Instant::now() + Duration::from_secs(1);
        while !shared.state.lock().unwrap().active {
            assert!(
                Instant::now() < deadline,
                "precise receiver did not activate"
            );
            thread::yield_now();
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn delivery_racing_native_wait_cannot_be_lost() {
        for value in 0..128 {
            let (sender, receiver) = channel(1).unwrap();
            let shared = sender.shared.clone();
            let join = thread::spawn(move || receiver.recv_timeout(MAX_PRECISE_WAIT, true));
            active(&shared);
            sender.send(value).unwrap();
            assert_eq!(join.join().unwrap().unwrap(), value);
            assert!(!shared.state.lock().unwrap().active);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn last_sender_drop_wakes_an_active_precise_receiver() {
        let (sender, receiver) = channel::<u32>(1).unwrap();
        let shared = sender.shared.clone();
        let (done, received) = mpsc::channel();
        let join = thread::spawn(move || {
            done.send(receiver.recv_timeout(MAX_PRECISE_WAIT, true))
                .unwrap();
        });
        active(&shared);
        drop(sender);
        assert!(matches!(
            received.recv_timeout(Duration::from_secs(1)).unwrap(),
            Err(Error::Disconnected)
        ));
        join.join().unwrap();
        assert!(!shared.state.lock().unwrap().active);
    }

    #[test]
    fn bounded_backpressure_preserves_fifo() {
        let (sender, receiver) = channel(1).unwrap();
        sender.send(1).unwrap();
        let second = sender.clone();
        let (done, received) = mpsc::channel();
        let join = thread::spawn(move || {
            second.send(2).unwrap();
            done.send(()).unwrap();
        });
        assert!(matches!(
            received.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        assert_eq!(receiver.recv_timeout(MAX_PRECISE_WAIT, true).unwrap(), 1);
        assert_eq!(receiver.recv_timeout(MAX_PRECISE_WAIT, true).unwrap(), 2);
        received.recv_timeout(Duration::from_secs(1)).unwrap();
        join.join().unwrap();
        drop(sender);
        assert!(matches!(
            receiver.recv_timeout(MAX_PRECISE_WAIT, true),
            Err(Error::Disconnected)
        ));
    }

    #[test]
    fn alternating_standard_and_precise_receives_keep_every_message() {
        let (sender, receiver) = channel(2).unwrap();
        let join = thread::spawn(move || {
            for n in 0..1024 {
                sender.send(n).unwrap();
            }
        });
        for n in 0..1024 {
            assert_eq!(
                receiver.recv_timeout(MAX_PRECISE_WAIT, n % 2 == 0).unwrap(),
                n
            );
        }
        join.join().unwrap();
        assert!(matches!(
            receiver.recv_timeout(MAX_PRECISE_WAIT, true),
            Err(Error::Disconnected)
        ));
    }

    #[test]
    fn multiple_senders_keep_each_producers_order_and_close_once_all_drop() {
        let (sender, receiver) = channel(1).unwrap();
        let mut joins = Vec::new();
        for producer in 0..2 {
            let sender = sender.clone();
            joins.push(thread::spawn(move || {
                for n in 0..128 {
                    sender.send((producer, n)).unwrap();
                }
            }));
        }
        drop(sender);
        let mut next = [0; 2];
        for _ in 0..256 {
            let (producer, n) = receiver.recv_timeout(MAX_PRECISE_WAIT, true).unwrap();
            assert_eq!(next[producer], n);
            next[producer] += 1;
        }
        assert_eq!(next, [128, 128]);
        for join in joins {
            join.join().unwrap();
        }
        assert!(matches!(receiver.recv(), Err(Error::Disconnected)));
    }

    #[test]
    fn wake_failure_is_sticky_for_senders_and_all_receive_modes() {
        let (sender, receiver) = channel::<u32>(1).unwrap();
        receiver.shared.state.lock().unwrap().failed = true;
        assert!(matches!(sender.send(42), Err(Error::Native(_))));
        assert!(matches!(receiver.recv(), Err(Error::Native(_))));
        for precise in [false, true] {
            assert!(matches!(
                receiver.recv_timeout(Duration::ZERO, precise),
                Err(Error::Native(_))
            ));
        }
    }

    #[test]
    fn repeated_empty_waits_never_leak_an_early_timer_event() {
        let (_sender, receiver) = channel::<u32>(1).unwrap();
        for n in 0..64 {
            let delay = Duration::from_micros(100);
            let begin = Instant::now();
            assert!(matches!(
                receiver.recv_timeout(delay, n % 2 == 0),
                Err(Error::Timeout)
            ));
            assert!(begin.elapsed() >= delay);
        }
    }

    #[test]
    fn poisoned_wake_state_rejects_input_and_receives() {
        let (sender, receiver) = channel::<u32>(1).unwrap();
        let shared = sender.shared.clone();
        assert!(
            thread::spawn(move || {
                let _state = shared.state.lock().unwrap();
                panic!("owned wake lock poison probe");
            })
            .join()
            .is_err()
        );
        assert!(matches!(sender.send(42), Err(Error::Native(_))));
        assert!(matches!(receiver.recv(), Err(Error::Native(_))));
        assert!(matches!(
            receiver.recv_timeout(MAX_PRECISE_WAIT, true),
            Err(Error::Native(_))
        ));
    }

    #[test]
    fn dropping_receiver_unblocks_a_full_sender() {
        let (sender, receiver) = channel(1).unwrap();
        sender.send(1).unwrap();
        let join = thread::spawn(move || sender.send(2));
        drop(receiver);
        assert!(matches!(join.join().unwrap(), Err(Error::Disconnected)));
    }
}
