//! A sleeping watchdog that holds a target only for the armed operation.
//! Expiry and disarming share a lock across operations and realms.
#[cfg(all(
    feature = "startup-profile",
    target_os = "macos",
    target_arch = "aarch64"
))]
use crate::wait_profile as waits;
use rook_protocol::execution_profile::{self as profile, WatchdogStep};
#[cfg(all(
    feature = "startup-profile",
    target_os = "macos",
    target_arch = "aarch64"
))]
use std::sync::atomic::{AtomicU32, Ordering};
use std::{
    sync::{Arc, Mutex},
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
    scheduled_wake: Option<Instant>,
    shutdown: bool,
}
type Shared<T> = Arc<Mutex<State<T>>>;

pub struct Watchdog<T> {
    shared: Shared<T>,
    thread: Option<JoinHandle<()>>,
    wake: rook_channel::Sender<()>,
    #[cfg(all(
        feature = "startup-profile",
        target_os = "macos",
        target_arch = "aarch64"
    ))]
    wait_observer: Option<waits::Observer>,
}
pub struct Guard<T> {
    shared: Shared<T>,
    finished: bool,
}
impl<T: Send + 'static> Watchdog<T> {
    pub fn new(terminate: impl Fn(T) + Send + 'static) -> Result<Self, String> {
        let shared = Arc::new(Mutex::new(State {
            armed: None::<Armed<T>>,
            scheduled_wake: None,
            shutdown: false,
        }));
        let (wake, receiver) = rook_channel::channel(1)
            .map_err(|error| format!("cannot create watchdog wake: {error}"))?;
        let copy = shared.clone();
        #[cfg(all(
            feature = "startup-profile",
            target_os = "macos",
            target_arch = "aarch64"
        ))]
        let (wait_observer, watchdog_port) = {
            let port = Arc::new(AtomicU32::new(0));
            (waits::Observer::new(port.clone()), port)
        };
        let thread = std::thread::Builder::new()
            .name("rook-deadline".into())
            .spawn(move || {
                #[cfg(all(
                    feature = "startup-profile",
                    target_os = "macos",
                    target_arch = "aarch64"
                ))]
                watchdog_port.store(waits::current_thread(), Ordering::Release);
                loop {
                    profile::watchdog_step(WatchdogStep::Lock);
                    let next_check = {
                        let mut state = copy.lock().expect("watchdog lock poisoned");
                        profile::watchdog_step(WatchdogStep::StateAcquired);
                        state.scheduled_wake = None;
                        if state.shutdown {
                            return;
                        }
                        if let Some(armed) = state.armed.as_mut().filter(|a| a.target.is_some()) {
                            let now = Instant::now();
                            if now >= armed.deadline {
                                // Expiry and disarming own the same lock across realms.
                                profile::watchdog_step(WatchdogStep::TerminateBegin);
                                profile::watchdog(false);
                                terminate(armed.target.take().expect("watchdog target armed"));
                                profile::watchdog(true);
                                profile::watchdog_step(WatchdogStep::TerminateEnd);
                                None
                            } else {
                                let wake = armed.deadline.min(now + rook_channel::MAX_PRECISE_WAIT);
                                state.scheduled_wake = Some(wake);
                                Some(wake)
                            }
                        } else {
                            None
                        }
                    };
                    let result = if let Some(next_check) = next_check {
                        profile::watchdog_step(WatchdogStep::PreciseWait);
                        receiver.recv_precise_until(next_check)
                    } else {
                        profile::watchdog_step(WatchdogStep::IdleWait);
                        receiver.recv()
                    };
                    profile::watchdog_step(match &result {
                        Ok(()) => WatchdogStep::WakeSignal,
                        Err(rook_channel::Error::Timeout) => WatchdogStep::WakeTimeout,
                        Err(_) => WatchdogStep::WakeError,
                    });
                    if matches!(result, Ok(()) | Err(rook_channel::Error::Timeout)) {
                        continue;
                    }
                    let mut state = copy.lock().expect("watchdog lock poisoned");
                    state.shutdown = true;
                    if let Some(target) = state.armed.as_mut().and_then(|armed| armed.target.take())
                    {
                        terminate(target);
                    }
                    return;
                }
            })
            .map_err(|error| format!("cannot start watchdog: {error}"))?;
        Ok(Self {
            shared,
            thread: Some(thread),
            wake,
            #[cfg(all(
                feature = "startup-profile",
                target_os = "macos",
                target_arch = "aarch64"
            ))]
            wait_observer,
        })
    }

    #[cfg(all(
        feature = "startup-profile",
        target_os = "macos",
        target_arch = "aarch64"
    ))]
    pub fn observe_waits(&self) -> Option<waits::Scope<'_>> {
        self.wait_observer.as_ref().map(waits::Observer::begin)
    }

    pub fn arm(&self, deadline: Instant, target: T) -> Result<Guard<T>, String> {
        let mut state = self.shared.lock().expect("watchdog lock poisoned");
        profile::mark("watchdog.arm.locked");
        if state.shutdown || state.armed.is_some() {
            return Err("watchdog already armed or closed".into());
        }
        // Only wake the monitor if it has no pending timer at or before this
        // deadline. Cumulative operations within one document load advance the
        // wall-clock deadline forward, so an existing timer already wakes in
        // time to re-check or terminate without per-operation lock contention.
        let need_wake = state.scheduled_wake.is_none_or(|wake| deadline < wake);
        state.armed = Some(Armed {
            deadline,
            target: Some(target),
        });
        // Wake the monitor after releasing the state lock so it can inspect
        // the new target without contending with the arm operation.
        drop(state);
        if need_wake {
            profile::mark("watchdog.arm.notify");
            if let Err(error) = self.wake.notify() {
                let mut state = self.shared.lock().expect("watchdog lock poisoned");
                state.armed = None;
                state.shutdown = true;
                return Err(format!("cannot signal watchdog: {error}"));
            }
        }
        Ok(Guard {
            shared: self.shared.clone(),
            finished: false,
        })
    }
}
impl<T> Guard<T> {
    pub fn finish(mut self) -> bool {
        let mut state = self.shared.lock().expect("watchdog lock poisoned");
        profile::cpu_mark("watchdog.finish.locked");
        let expired = state
            .armed
            .take()
            .is_none_or(|armed| armed.target.is_none() || Instant::now() >= armed.deadline);
        self.finished = true;
        // An old timer can wake and find no armed target. A subsequent arm
        // or shutdown always signals the monitor, so disarming need not.
        expired
    }
}
impl<T> Drop for Guard<T> {
    fn drop(&mut self) {
        if !self.finished {
            self.shared.lock().expect("watchdog lock poisoned").armed = None;
        }
    }
}
impl<T> Drop for Watchdog<T> {
    fn drop(&mut self) {
        #[cfg(all(
            feature = "startup-profile",
            target_os = "macos",
            target_arch = "aarch64"
        ))]
        drop(self.wait_observer.take());
        {
            let mut state = self.shared.lock().expect("watchdog lock poisoned");
            state.shutdown = true;
            state.armed = None;
        }
        let _ = self.wake.notify();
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
    fn parser_reply_uses_the_remaining_navigation_budget() {
        use rook_protocol::{EXECUTION_TIMEOUT_MS, Request, ResourceReply};

        let mut engine = crate::Engine::new(true, "https://example.org/", true, true).unwrap();
        let waiting = engine.execute(&Request {
            html: Some("<script src='/parser.js'></script><p>Unfinished</p>".into()),
            ..Default::default()
        });
        assert!(waiting.ok && !waiting.document_complete);
        let script = waiting.resource_request.expect("parser-blocking request");
        // Leave 10 ms of the cumulative budget for this parser-blocking reply.
        // Seed the earlier work so the test does not depend on a busy-loop
        // duration in the first segment under a loaded host scheduler.
        let budget_us = u128::from(EXECUTION_TIMEOUT_MS) * 1000;
        engine.load_execution_us = budget_us - 10_000;
        let response = engine.execute(&Request {
            resource_reply: Some(ResourceReply {
                token: script.token,
                source: Some("const end = performance.now() + 50; while (performance.now() < end) {} console.log('finished')".into()),
                url: Some(script.url),
                encoding: None,
                image: None,
                error: None,
            }),
            ..Default::default()
        });
        assert_eq!(
            response.error.as_deref(),
            Some("execution deadline exceeded")
        );
        assert!(response.execution_us >= budget_us);
        assert!(!response.ok && !response.realm_valid && !response.document_complete);
        assert!(response.snapshot.is_none());
        assert!(!response.console.iter().any(|line| line == "finished"));
    }

    #[test]
    fn fatal_background_load_reports_its_total_once() {
        use rook_protocol::Request;
        let mut engine = crate::Engine::new(true, "https://example.org/", true, true).unwrap();
        engine.execute(&Request {
            source: "window.addEventListener('load',()=>{console.warn('started');while(true){}})"
                .into(),
            ..Default::default()
        });
        assert!(engine.is_valid());
        // The parser and its dependencies have just become ready.
        engine.dom_ready = true;
        assert!(
            engine
                .operation(&Request::default(), crate::Mode::Background)
                .is_none()
        );
        let report = engine.report(true);
        assert!(!report.ok && !report.realm_valid && !report.document_complete);
        assert_eq!(report.error.as_deref(), Some("execution deadline exceeded"));
        assert_eq!(report.console, ["started"]);
        assert!(report.execution_us >= u128::from(rook_protocol::EXECUTION_TIMEOUT_MS) * 1000);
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

    #[test]
    fn reused_wake_fires_later_and_earlier_deadlines_accurately() {
        let (send, receive) = mpsc::channel();
        let watchdog =
            Watchdog::new(move |target| send.send((target, Instant::now())).unwrap()).unwrap();

        // Arm an initial timer and wait briefly so the monitor records scheduled_wake.
        let base = Instant::now();
        let first = watchdog
            .arm(base + Duration::from_millis(80), 1u32)
            .unwrap();
        std::thread::sleep(Duration::from_millis(10));
        assert!(!first.finish());

        // Arm a later deadline (does not need to re-wake the monitor); it must
        // still fire promptly once its own deadline arrives.
        let second_deadline = base + Duration::from_millis(120);
        let second = watchdog.arm(second_deadline, 2u32).unwrap();
        let (target, fired_at) = receive.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(target, 2);
        assert!(fired_at >= second_deadline);
        assert!(second.finish());

        // Now arm a far-future timer, disarm it, and arm a much shorter deadline
        // (< scheduled_wake); the monitor must wake early and fire promptly.
        let far = watchdog
            .arm(Instant::now() + Duration::from_secs(2), 3u32)
            .unwrap();
        std::thread::sleep(Duration::from_millis(10));
        assert!(!far.finish());

        let short_start = Instant::now();
        let short_deadline = short_start + Duration::from_millis(40);
        let short = watchdog.arm(short_deadline, 4u32).unwrap();
        let (target, fired_at) = receive.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(target, 4);
        assert!(fired_at >= short_deadline);
        assert!(fired_at.duration_since(short_start) < Duration::from_millis(500));
        assert!(short.finish());
    }
}
