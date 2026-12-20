//! A sleeping watchdog that holds a target only for the armed operation.
//! Expiry and disarming share a lock across operations and realms.
use std::{
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::Instant,
};

struct Armed<T> {
    deadline: Instant,
    // Expiry takes ownership while holding the same lock as finish/drop.
    target: Option<T>,
}
struct State<T> {
    armed: Option<Armed<T>>,
    shutdown: bool,
}
type Shared<T> = Arc<(Mutex<State<T>>, Condvar)>;

pub struct Watchdog<T> {
    shared: Shared<T>,
    thread: Option<JoinHandle<()>>,
}
pub struct Guard<T> {
    shared: Shared<T>,
    finished: bool,
}
impl<T: Send + 'static> Watchdog<T> {
    pub fn new(terminate: impl Fn(T) + Send + 'static) -> Result<Self, String> {
        let shared = Arc::new((
            Mutex::new(State {
                armed: None::<Armed<T>>,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let copy = shared.clone();
        let thread = std::thread::Builder::new()
            .name("rook-deadline".into())
            .spawn(move || {
                let (lock, changed) = &*copy;
                let mut state = lock.lock().expect("watchdog lock poisoned");
                loop {
                    if state.shutdown {
                        return;
                    }
                    if let Some(armed) = state.armed.as_mut().filter(|a| a.target.is_some()) {
                        let now = Instant::now();
                        if now >= armed.deadline {
                            // Keep the mutex through termination. finish() cannot
                            // return before this call or hand off to another realm.
                            terminate(armed.target.take().expect("watchdog target armed"));
                        } else {
                            let remaining = armed.deadline - now;
                            (state, _) = changed
                                .wait_timeout(state, remaining)
                                .expect("watchdog lock poisoned");
                        }
                    } else {
                        state = changed.wait(state).expect("watchdog lock poisoned");
                    }
                }
            })
            .map_err(|error| format!("cannot start watchdog: {error}"))?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }
    pub fn arm(&self, deadline: Instant, target: T) -> Result<Guard<T>, String> {
        let (lock, changed) = &*self.shared;
        let mut state = lock.lock().expect("watchdog lock poisoned");
        if state.shutdown || state.armed.is_some() {
            return Err("watchdog already armed or closed".into());
        }
        state.armed = Some(Armed {
            deadline,
            target: Some(target),
        });
        changed.notify_one();
        Ok(Guard {
            shared: self.shared.clone(),
            finished: false,
        })
    }
}
impl<T> Guard<T> {
    pub fn finish(mut self) -> bool {
        let (lock, changed) = &*self.shared;
        let mut state = lock.lock().expect("watchdog lock poisoned");
        let expired = state
            .armed
            .take()
            .is_none_or(|armed| armed.target.is_none() || Instant::now() >= armed.deadline);
        self.finished = true;
        changed.notify_one();
        expired
    }
}
impl<T> Drop for Guard<T> {
    fn drop(&mut self) {
        if !self.finished {
            let (lock, changed) = &*self.shared;
            lock.lock().expect("watchdog lock poisoned").armed = None;
            changed.notify_one();
        }
    }
}
impl<T> Drop for Watchdog<T> {
    fn drop(&mut self) {
        let (lock, changed) = &*self.shared;
        {
            let mut state = lock.lock().expect("watchdog lock poisoned");
            state.shutdown = true;
            state.armed = None;
        }
        changed.notify_one();
        if let Some(thread) = self.thread.take() {
            thread.join().expect("watchdog thread failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn cancelled_deadline_cannot_expire_a_different_target() {
        let (send, receive) = mpsc::channel();
        let watchdog = Watchdog::new(move |target| send.send(target).unwrap()).unwrap();
        let guard = watchdog
            .arm(Instant::now() + Duration::from_millis(250), 1)
            .unwrap();
        assert!(watchdog.arm(Instant::now(), 2).is_err());
        assert!(!guard.finish());
        let next = watchdog
            .arm(Instant::now() + Duration::from_secs(2), 2)
            .unwrap();
        assert!(receive.recv_timeout(Duration::from_millis(350)).is_err());
        assert!(!next.finish());
        let expired = watchdog.arm(Instant::now(), 3).unwrap();
        assert_eq!(receive.recv_timeout(Duration::from_secs(2)).unwrap(), 3);
        assert!(watchdog.arm(Instant::now(), 4).is_err());
        assert!(expired.finish());
    }

    #[test]
    fn dropped_guard_disarms_and_shutdown_joins() {
        let (send, receive) = mpsc::channel();
        let watchdog = Watchdog::new(move |target| send.send(target).unwrap()).unwrap();
        let target = Arc::new(1);
        drop(
            watchdog
                .arm(Instant::now() + Duration::from_secs(10), target.clone())
                .unwrap(),
        );
        assert_eq!(Arc::strong_count(&target), 1);
        drop(watchdog);
        assert!(receive.recv().is_err());
    }

    #[test]
    fn timeout_during_load_does_not_publish_a_finished_page() {
        use rook_protocol::Request;
        let mut engine = crate::Engine::new(true, "https://example.org/", true, true).unwrap();
        let response = engine.execute(&Request {
            html: Some("<script>window.addEventListener('load',()=>{console.log('started');while(true){}})</script>".into()),
            ..Default::default()
        });
        assert_eq!(
            response.error.as_deref(),
            Some("execution deadline exceeded")
        );
        assert!(response.console.iter().any(|line| line == "started"));
        assert!(!response.ok && !response.realm_valid && !response.document_complete);
        assert!(response.snapshot.is_none());
        assert_eq!(engine.report(false).execution_us, 0);
    }

    #[test]
    fn fatal_background_load_reports_its_total_once() {
        use rook_protocol::Request;
        let mut engine = crate::Engine::new(true, "https://example.org/", true, true).unwrap();
        engine.execute(&Request {
            source: "window.addEventListener('load',()=>{while(true){}})".into(),
            ..Default::default()
        });
        assert!(engine.is_valid());
        // The parser and its dependencies have just become ready.
        engine.dom_ready = true;
        let failed = engine.operation(&Request::default(), crate::Mode::Background);
        assert_eq!(failed.error.as_deref(), Some("execution deadline exceeded"));
        let report = engine.report(true);
        assert!(!report.ok && !report.realm_valid && !report.document_complete);
        assert_eq!(report.execution_us, failed.execution_us);
        assert!(report.execution_us > 0);
        assert_eq!(engine.report(false).execution_us, 0);
    }

    #[test]
    fn worker_reuses_watchdog_after_v8_timeout_with_a_fresh_realm() {
        use crate::DocumentRuntime;
        use rook_protocol::Request;
        use std::rc::Rc;

        let mut worker = DocumentRuntime::default();
        assert!(worker.watchdog.is_none());
        let mut first = worker
            .new_document(&Request::default(), Vec::new(), None, None)
            .unwrap();
        let monitor = first.watchdog.clone();
        let expired = first.execute(&Request {
            source: "globalThis.previous = true; while (true) {}".into(),
            ..Default::default()
        });
        assert_eq!(
            expired.error.as_deref(),
            Some("execution deadline exceeded")
        );
        assert!(!expired.realm_valid);
        drop(first);

        let mut second = worker
            .new_document(&Request::default(), Vec::new(), None, None)
            .unwrap();
        assert!(Rc::ptr_eq(&monitor, &second.watchdog));
        let response = second.execute(&Request {
            source: "JSON.stringify([typeof previous, 42])".into(),
            ..Default::default()
        });
        assert!(response.ok);
        assert_eq!(response.result.as_deref(), Some("[\"undefined\",42]"));
    }
}
