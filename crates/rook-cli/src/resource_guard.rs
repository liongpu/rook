//! Parent-owned native usage budgets. Sampling can overshoot; this is not an OS
//! hard RSS cap. Worker code cannot change thresholds, stop the guard or catch
//! the SIGKILL issued through its still-owned Child handle.
use crate::worker::Job;
use rook_process::{Sampler, Usage};
use std::{
    io,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub(crate) const CPU_NS: u64 = rook_protocol::WORKER_CPU_SECONDS * 1_000_000_000;
pub(crate) const MEMORY_BYTES: u64 = 256 * 1024 * 1024;
pub(crate) const WORKER_POOL_RSS_BYTES: u64 = 512 * 1024 * 1024;
pub(crate) const INTERVAL: Duration = Duration::from_millis(10);
pub(crate) const EXECUTION_RETIRED: &str = "broker execution watchdog retired worker";

#[derive(Default)]
pub(crate) struct WorkerRssPool(Mutex<u64>);

struct RssCharge {
    pool: Arc<WorkerRssPool>,
    bytes: u64,
}

impl RssCharge {
    fn observe(&mut self, bytes: u64) -> Result<(), &'static str> {
        if bytes == self.bytes {
            return Ok(());
        }
        let mut total = self
            .pool
            .0
            .lock()
            .map_err(|_| "worker pool RSS accounting unavailable")?;
        // Only per-worker samples within their individual limit reach here.
        let next = *total - self.bytes + bytes;
        if next > WORKER_POOL_RSS_BYTES {
            return Err("broker worker pool RSS budget exceeded; close and recreate session");
        }
        *total = next;
        self.bytes = bytes;
        Ok(())
    }
}

impl Drop for RssCharge {
    fn drop(&mut self) {
        let mut total = self.pool.0.lock().unwrap_or_else(|p| p.into_inner());
        *total -= self.bytes;
    }
}

#[derive(Default)]
pub(crate) struct Budget {
    last: Option<Usage>,
    raw_cpu: Option<u64>,
    cpu_credit: u64,
    bootstrapping: bool,
}
impl Budget {
    fn startup() -> Self {
        Self {
            bootstrapping: true,
            ..Self::default()
        }
    }
    fn finish_bootstrap(&mut self) -> Result<(), &'static str> {
        if !self.bootstrapping {
            return Err("worker bootstrap already sealed");
        }
        self.bootstrapping = false;
        Ok(())
    }
    pub(crate) fn observe(&mut self, mut value: Usage) -> Result<(), &'static str> {
        let raw = value.cpu_ns;
        if let Some(old) = self.last {
            if old.start != value.start {
                return Err("worker resource accounting identity/counter changed");
            }
            let previous = self.raw_cpu.unwrap_or(old.cpu_ns);
            if raw < previous {
                if !self.bootstrapping {
                    return Err("worker resource accounting identity/counter changed");
                }
                // A trusted pre-input exec can replace a task's CPU snapshot.
                // Charge the ENTIRE previous raw value again, never refund it.
                self.cpu_credit = self
                    .cpu_credit
                    .checked_add(previous)
                    .ok_or("worker CPU accounting overflow")?;
            }
            value.peak_footprint_bytes = value.peak_footprint_bytes.max(old.peak_footprint_bytes);
        }
        value.cpu_ns = raw
            .checked_add(self.cpu_credit)
            .ok_or("worker CPU accounting overflow")?;
        self.raw_cpu = Some(raw);
        self.last = Some(value);
        if value.cpu_ns >= CPU_NS {
            return Err("worker CPU budget exceeded; close and recreate session");
        }
        if value.resident_bytes > MEMORY_BYTES {
            return Err("worker resident-memory budget exceeded; close and recreate session");
        }
        if value.peak_footprint_bytes > MEMORY_BYTES {
            return Err("worker peak-footprint budget exceeded; close and recreate session");
        }
        Ok(())
    }
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn last(&self) -> Option<Usage> {
        self.last
    }
}

#[derive(Default)]
struct ExecutionWindow {
    sequence: u64,
    recovery_deadline: Option<Instant>,
}
impl ExecutionWindow {
    fn update(
        &mut self,
        sequence: u64,
        remaining_us: Option<u64>,
        now: Instant,
    ) -> Result<(), String> {
        match remaining_us {
            Some(us)
                if self.recovery_deadline.is_none()
                    && self.sequence.checked_add(1) == Some(sequence)
                    && (1..=rook_protocol::EXECUTION_TIMEOUT_MS * 1_000).contains(&us) =>
            {
                self.sequence = sequence;
                // Receipt is no earlier than the worker's actual execution start.
                // One native sample interval also lets a delayed finish frame
                // reach the parent. The worker still rejects at its own cutoff.
                self.recovery_deadline = Some(now + Duration::from_micros(us) + INTERVAL);
            }
            None if self.sequence == sequence && self.recovery_deadline.is_some() => {
                self.recovery_deadline = None;
            }
            _ => return Err("invalid worker execution notification".into()),
        }
        Ok(())
    }
}

#[derive(Default)]
struct State {
    stopped: bool,
    reason: Option<String>,
    budget: Budget,
    rss: Option<RssCharge>,
    execution: ExecutionWindow,
}
type Reader = Box<dyn Fn(u32) -> io::Result<Usage> + Send + Sync>;
pub(crate) type DiagnosticWait = Box<dyn FnMut(Instant) -> io::Result<bool> + Send>;
struct Core {
    job: Arc<Mutex<Job>>,
    state: Mutex<State>,
    changed: Condvar,
    read: Reader,
    retire: Box<dyn Fn() + Send + Sync>,
}
fn accounting_detail(
    reason: &str,
    pid: u32,
    previous: Option<Usage>,
    observed: Option<Usage>,
) -> String {
    if reason == "worker resource accounting identity/counter changed" {
        format!("{reason}; pid={pid}, previous={previous:?}, observed={observed:?}")
    } else {
        reason.into()
    }
}
fn status(job: &mut Job) -> Result<bool, ()> {
    if !job.1 {
        return Err(());
    }
    match job.0.try_wait() {
        Ok(Some(_)) => Ok(true),
        Ok(None) => Ok(false),
        Err(_) => {
            job.1 = false;
            Err(())
        }
    }
}
impl Core {
    fn retire_worker(
        &self,
        mut job: MutexGuard<'_, Job>,
        mut state: MutexGuard<'_, State>,
        reason: String,
    ) {
        state.reason = Some(reason);
        state.stopped = true;
        // Preserve the stable reason before touching the child. A child may
        // have exited during a diagnostic read, so recheck owned status.
        if matches!(status(&mut job), Ok(false)) {
            let _ = job.0.kill();
        }
        drop(state);
        drop(job);
        (self.retire)();
        crate::worker::kill_job(&self.job);
        self.worker_exited();
    }

    fn reject_diagnostics(&self, error: io::Error) {
        let job = self.job.lock().unwrap_or_else(|p| p.into_inner());
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if !state.stopped {
            self.retire_worker(job, state, error.to_string());
        }
    }

    fn worker_exited(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.stopped = true;
        state.rss.take();
        self.changed.notify_all();
    }

    fn observed_exit(&self, job: MutexGuard<'_, Job>) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.stopped {
            return;
        }
        // Close the grant gate before calling into the document scope. A
        // worker can exit without tripping a sampled budget or a client call.
        state.stopped = true;
        drop(state);
        drop(job);
        (self.retire)();
        self.worker_exited();
    }

    fn check(&self) -> Result<(), String> {
        {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(reason) = &state.reason {
                return Err(reason.clone());
            }
            if state.stopped {
                return Ok(());
            }
        }
        // Holding the owned Child lock through observation and kill prevents a
        // reaped PID from being reused as a signal target. No callback takes
        // scope/storage locks while this lock is held.
        let mut job = self.job.lock().unwrap_or_else(|p| p.into_inner());
        let before = status(&mut job);
        if matches!(before, Ok(true)) {
            self.observed_exit(job);
            return Ok(());
        }
        let reading = if before.is_ok() {
            (self.read)(job.0.id())
        } else {
            Err(io::Error::other("worker ownership unavailable"))
        };
        // Recheck ownership after observation, even on success. A reaped PID
        // or a failed wait must never be used as a new signal target.
        let after = status(&mut job);
        if matches!(after, Ok(true)) {
            self.observed_exit(job);
            return Ok(());
        }
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(reason) = &state.reason {
            return Err(reason.clone());
        }
        if state.stopped {
            return Ok(());
        }
        let observed = reading.as_ref().ok().copied();
        let previous = state.budget.last();
        let previous_raw = state.budget.raw_cpu;
        let credit = state.budget.cpu_credit;
        let bootstrapping = state.budget.bootstrapping;
        let result = if before.is_err() || after.is_err() {
            Err("worker process ownership unavailable")
        } else if self.job.is_poisoned() || self.state.is_poisoned() {
            Err("worker resource guard lock poisoned")
        } else if state
            .execution
            .recovery_deadline
            .is_some_and(|end| Instant::now() >= end)
        {
            Err(EXECUTION_RETIRED)
        } else {
            match reading {
                Ok(value) => state.budget.observe(value).and_then(|()| {
                    if let Some(charge) = &mut state.rss {
                        charge.observe(value.resident_bytes)?;
                    }
                    Ok(())
                }),
                Err(_) => Err("worker resource accounting unavailable"),
            }
        };
        if let Err(reason) = result {
            let mut reason = accounting_detail(reason, job.0.id(), previous, observed);
            if reason.starts_with("worker resource accounting identity/counter changed") {
                reason.push_str(&format!("; previous_raw_cpu_ns={previous_raw:?}, startup_credit_ns={credit}, bootstrapping={bootstrapping}"));
            }
            self.retire_worker(job, state, reason.clone());
            return Err(reason);
        }
        Ok(())
    }
}

pub(crate) struct Guard {
    core: Arc<Core>,
    thread: Option<JoinHandle<()>>,
}
pub(crate) struct Cancellation(Arc<Core>);
pub(crate) struct ExecutionMonitor(Arc<Core>);
impl ExecutionMonitor {
    pub(crate) fn update(&self, sequence: u64, remaining_us: Option<u64>) -> Result<(), String> {
        let mut state = self
            .0
            .state
            .lock()
            .map_err(|_| "worker resource guard lock poisoned")?;
        if state.stopped {
            return Err("session worker unavailable".into());
        }
        state
            .execution
            .update(sequence, remaining_us, Instant::now())
    }
}
impl Cancellation {
    pub(crate) fn cancel(&self) {
        let job = self.0.job.lock().unwrap_or_else(|p| p.into_inner());
        let state = self.0.state.lock().unwrap_or_else(|p| p.into_inner());
        if !state.stopped {
            self.0
                .retire_worker(job, state, "parser iframe attachment revoked".into());
        } else {
            drop(state);
            drop(job);
            (self.0.retire)();
            crate::worker::kill_job(&self.0.job);
        }
    }
}
impl Guard {
    pub(crate) fn execution_monitor(&self) -> ExecutionMonitor {
        ExecutionMonitor(self.core.clone())
    }
    pub(crate) fn cancellation(&self) -> Cancellation {
        Cancellation(self.core.clone())
    }
    pub(crate) fn start(
        job: Arc<Mutex<Job>>,
        pool: Option<Arc<WorkerRssPool>>,
        diagnostics: Option<DiagnosticWait>,
        retire: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let sampler = Sampler::new().map_err(|_| "native resource accounting unavailable")?;
        Self::with_budget(
            job,
            Box::new(move |pid| sampler.read(pid)),
            Box::new(retire),
            State {
                budget: Budget::startup(),
                rss: pool.map(|pool| RssCharge { pool, bytes: 0 }),
                ..State::default()
            },
            diagnostics,
        )
    }
    #[cfg(test)]
    fn with_reader(
        job: Arc<Mutex<Job>>,
        read: Reader,
        retire: Box<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        Self::with_budget(job, read, retire, State::default(), None)
    }
    fn with_budget(
        job: Arc<Mutex<Job>>,
        read: Reader,
        retire: Box<dyn Fn() + Send + Sync>,
        state: State,
        mut diagnostics: Option<DiagnosticWait>,
    ) -> Result<Self, String> {
        let core = Arc::new(Core {
            job,
            state: Mutex::new(state),
            changed: Condvar::new(),
            read,
            retire,
        });
        core.check()?;
        let monitor = core.clone();
        let thread = std::thread::Builder::new()
            .name("rook-resources".into())
            .spawn(move || {
                loop {
                    let _ = monitor.check();
                    let state = monitor.state.lock().unwrap_or_else(|p| p.into_inner());
                    if state.stopped {
                        drop(state);
                        if let Some(wait) = &mut diagnostics {
                            // The child may exit with diagnostics still in the pipe.
                            let _ = wait(Instant::now());
                        }
                        break;
                    }
                    if let Some(wait) = &mut diagnostics {
                        drop(state);
                        match wait(Instant::now() + INTERVAL) {
                            Ok(true) => {}
                            Ok(false) => diagnostics = None,
                            Err(error) => {
                                monitor.reject_diagnostics(error);
                                break;
                            }
                        }
                    } else {
                        drop(monitor.changed.wait_timeout(state, INTERVAL));
                    }
                }
            })
            .map_err(|e| format!("cannot start worker resource guard: {e}"))?;
        Ok(Self {
            core,
            thread: Some(thread),
        })
    }
    pub(crate) fn finish_bootstrap(&self) -> Result<(), String> {
        self.core.check()?;
        let mut state = self
            .core
            .state
            .lock()
            .map_err(|_| "worker resource guard lock poisoned")?;
        if let Some(reason) = &state.reason {
            return Err(reason.clone());
        }
        if state.stopped {
            return Err("worker bootstrap unavailable".into());
        }
        state.budget.finish_bootstrap().map_err(str::to_owned)
    }
    pub(crate) fn error(&self) -> Option<String> {
        self.core
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .reason
            .clone()
    }
    pub(crate) fn alive(&self) -> bool {
        !self
            .core
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .stopped
    }
    pub(crate) fn check(&self) -> Result<(), String> {
        self.core.check()
    }
    // Grant creation and the transition to a tripped guard share this lock.
    // A Load can finish creating its grants before retirement, or be rejected;
    // it cannot create a new grant after retirement has already revoked them.
    pub(crate) fn authorize<T>(
        &self,
        operation: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let state = self.core.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(reason) = &state.reason {
            return Err(reason.clone());
        }
        if state.stopped || state.budget.bootstrapping || self.core.state.is_poisoned() {
            return Err("session worker unavailable; close and recreate session".into());
        }
        let result = operation();
        drop(state);
        result
    }
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn last(&self) -> Option<Usage> {
        self.core
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .budget
            .last()
    }
    pub(crate) fn stop(&mut self) {
        self.core
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .stopped = true;
        self.core.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn execution_notifications_bracket_only_the_numbered_active_window() {
        let start = Instant::now();
        let mut execution = ExecutionWindow::default();
        assert!(execution.update(1, None, start).is_err());
        assert!(execution.update(2, Some(1), start).is_err());
        assert!(execution.update(1, Some(250_001), start).is_err());
        execution.update(1, Some(200_000), start).unwrap();
        assert_eq!(
            execution.recovery_deadline,
            Some(start + Duration::from_millis(200) + INTERVAL)
        );
        assert!(execution.update(2, Some(20_000), start).is_err());
        assert!(execution.update(2, None, start).is_err());
        execution.update(1, None, start).unwrap();
        assert!(execution.recovery_deadline.is_none());
        assert!(execution.update(1, Some(20_000), start).is_err());
        let after_network_wait = start + Duration::from_millis(350);
        execution
            .update(2, Some(50_000), after_network_wait)
            .unwrap();
        assert_eq!(
            execution.recovery_deadline,
            Some(after_network_wait + Duration::from_millis(50) + INTERVAL)
        );
    }

    #[test]
    fn pool_replaces_samples_and_releases_a_retired_charge() {
        let pool = Arc::new(WorkerRssPool::default());
        let charge = || RssCharge {
            pool: pool.clone(),
            bytes: 0,
        };
        let mut first = charge();
        let mut second = charge();
        let mut third = charge();
        let half = WORKER_POOL_RSS_BYTES / 2;

        first.observe(half).unwrap();
        second.observe(half).unwrap();
        assert!(third.observe(1).is_err());
        assert_eq!(*pool.0.lock().unwrap(), WORKER_POOL_RSS_BYTES);
        second.observe(half - 1).unwrap();
        third.observe(1).unwrap();
        third.observe(1).unwrap();
        assert!(second.observe(half).is_err());

        drop(first);
        second.observe(half).unwrap();
        assert_eq!(*pool.0.lock().unwrap(), half + 1);
    }

    fn usage() -> Usage {
        Usage {
            start: 1,
            cpu_ns: 0,
            resident_bytes: 0,
            peak_footprint_bytes: 0,
            exited: false,
        }
    }
    #[test]
    fn startup_exec_accounting_never_refunds_observed_cpu_or_peak() {
        let mut b = Budget::startup();
        b.observe(Usage {
            cpu_ns: 100,
            peak_footprint_bytes: 50,
            ..usage()
        })
        .unwrap();
        b.observe(Usage {
            cpu_ns: 90,
            peak_footprint_bytes: 1,
            ..usage()
        })
        .unwrap();
        assert_eq!(b.last().unwrap().cpu_ns, 190);
        assert_eq!(b.last().unwrap().peak_footprint_bytes, 50);
        b.finish_bootstrap().unwrap();
        b.observe(Usage {
            cpu_ns: 100,
            ..usage()
        })
        .unwrap();
        assert_eq!(b.last().unwrap().cpu_ns, 200);
        assert!(
            b.observe(Usage {
                cpu_ns: 99,
                ..usage()
            })
            .unwrap_err()
            .contains("identity/counter")
        );
    }
    #[test]
    fn startup_process_identity_changes_still_fail_closed() {
        let mut b = Budget::startup();
        b.observe(Usage {
            cpu_ns: 100,
            ..usage()
        })
        .unwrap();
        assert!(
            b.observe(Usage {
                start: 2,
                cpu_ns: 90,
                ..usage()
            })
            .unwrap_err()
            .contains("identity/counter")
        );
        assert_eq!(b.last().unwrap().cpu_ns, 100);
    }
    #[test]
    fn repeated_startup_counter_drops_exhaust_the_same_cpu_budget() {
        let mut b = Budget::startup();
        let high = CPU_NS / 3;
        for _ in 0..2 {
            b.observe(Usage {
                cpu_ns: high,
                ..usage()
            })
            .unwrap();
            b.observe(Usage {
                cpu_ns: 1,
                ..usage()
            })
            .unwrap();
        }
        assert!(
            b.observe(Usage {
                cpu_ns: high,
                ..usage()
            })
            .unwrap_err()
            .contains("CPU budget")
        );
    }
    #[test]
    fn sealing_startup_is_one_way_and_keeps_charges() {
        let mut b = Budget::startup();
        b.observe(Usage {
            cpu_ns: 100,
            ..usage()
        })
        .unwrap();
        b.observe(Usage {
            cpu_ns: 1,
            ..usage()
        })
        .unwrap();
        b.finish_bootstrap().unwrap();
        assert!(b.finish_bootstrap().is_err());
        assert!(!b.bootstrapping);
        assert_eq!(b.last().unwrap().cpu_ns, 101);
        b.observe(Usage {
            cpu_ns: 2,
            ..usage()
        })
        .unwrap();
        assert_eq!(b.last().unwrap().cpu_ns, 102);
    }
    #[cfg(unix)]
    #[test]
    fn no_resource_grant_precedes_bootstrap_sealing() {
        let child = rook_launch::spawn(c"/bin/sleep", &[c"30"], &[])
            .unwrap()
            .child;
        let job = Arc::new(Mutex::new(Job(child, true)));
        let mut guard = Guard::with_budget(
            job.clone(),
            Box::new(|_| Ok(usage())),
            Box::new(|| {}),
            State {
                budget: Budget::startup(),
                ..State::default()
            },
            None,
        )
        .unwrap();
        assert!(
            guard
                .authorize::<()>(|| panic!("grant before native bootstrap seal"))
                .is_err()
        );
        guard.finish_bootstrap().unwrap();
        assert!(guard.finish_bootstrap().is_err());
        assert_eq!(guard.authorize(|| Ok(7)).unwrap(), 7);
        guard.stop();
        crate::worker::kill_job(&job);
    }
    #[test]
    fn exact_cpu_and_memory_policy_boundaries() {
        let mut budget = Budget::default();
        assert!(
            budget
                .observe(Usage {
                    cpu_ns: CPU_NS - 1,
                    resident_bytes: MEMORY_BYTES,
                    peak_footprint_bytes: MEMORY_BYTES,
                    ..usage()
                })
                .is_ok()
        );
        assert!(
            budget
                .observe(Usage {
                    cpu_ns: CPU_NS,
                    resident_bytes: MEMORY_BYTES,
                    peak_footprint_bytes: MEMORY_BYTES,
                    ..usage()
                })
                .unwrap_err()
                .contains("CPU")
        );
        assert!(
            Budget::default()
                .observe(Usage {
                    resident_bytes: MEMORY_BYTES + 1,
                    ..usage()
                })
                .unwrap_err()
                .contains("resident-memory")
        );
    }
    #[test]
    fn freed_memory_still_trips_lifetime_peak() {
        assert!(
            Budget::default()
                .observe(Usage {
                    resident_bytes: 1,
                    peak_footprint_bytes: MEMORY_BYTES + 1,
                    ..usage()
                })
                .unwrap_err()
                .contains("peak-footprint")
        );
    }
    #[test]
    fn exec_task_peak_reset_does_not_clear_observed_peak() {
        let mut budget = Budget::default();
        budget
            .observe(Usage {
                cpu_ns: 1,
                peak_footprint_bytes: MEMORY_BYTES - 1,
                ..usage()
            })
            .unwrap();
        budget
            .observe(Usage {
                cpu_ns: 2,
                peak_footprint_bytes: 1,
                ..usage()
            })
            .unwrap();
        assert_eq!(
            budget.last().unwrap().peak_footprint_bytes,
            MEMORY_BYTES - 1
        );
    }
    #[test]
    fn changed_birth_or_decreasing_counters_fail_closed() {
        for value in [
            Usage {
                start: 2,
                ..usage()
            },
            usage(),
            Usage {
                cpu_ns: 1,
                ..usage()
            },
        ] {
            let mut budget = Budget::default();
            budget
                .observe(Usage {
                    cpu_ns: 2,
                    peak_footprint_bytes: 2,
                    ..usage()
                })
                .unwrap();
            assert!(
                budget
                    .observe(value)
                    .unwrap_err()
                    .contains("identity/counter")
            );
        }
    }
    #[test]
    fn identity_failure_keeps_bounded_native_counter_evidence() {
        let previous = Usage {
            start: 7,
            cpu_ns: 100,
            ..usage()
        };
        let observed = Usage {
            start: 7,
            cpu_ns: 90,
            ..usage()
        };
        let reason = Budget {
            last: Some(previous),
            ..Budget::default()
        }
        .observe(observed)
        .unwrap_err();
        let detail = accounting_detail(reason, 123, Some(previous), Some(observed));
        assert!(detail.starts_with("worker resource accounting identity/counter changed; pid=123"));
        assert!(detail.contains("cpu_ns: 100") && detail.contains("cpu_ns: 90"));
        assert!(detail.len() < 600);
        assert_eq!(
            accounting_detail("worker CPU budget exceeded", 123, Some(previous), None),
            "worker CPU budget exceeded"
        );
    }
    #[cfg(unix)]
    #[test]
    fn failed_accounting_kills_only_owned_child_and_revokes() {
        use std::os::unix::process::ExitStatusExt;
        use std::sync::atomic::{AtomicBool, Ordering};
        let child = rook_launch::spawn(c"/bin/sleep", &[c"30"], &[])
            .unwrap()
            .child;
        let job = Arc::new(Mutex::new(Job(child, true)));
        let revoked = Arc::new(AtomicBool::new(false));
        let flag = revoked.clone();
        let guard = Guard::with_reader(
            job.clone(),
            Box::new(|_| Err(io::Error::other("owned failure probe"))),
            Box::new(move || {
                flag.store(true, Ordering::Release);
            }),
        );
        assert!(guard.err().unwrap().contains("accounting unavailable"));
        assert!(revoked.load(Ordering::Acquire));
        assert_eq!(job.lock().unwrap().0.wait().unwrap().signal(), Some(9));
    }

    #[cfg(unix)]
    #[test]
    fn a_reaped_child_revokes_once_without_sampling_or_signalling() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let mut child = rook_launch::spawn(c"/usr/bin/true", &[], &[])
            .unwrap()
            .child;
        assert!(child.wait().unwrap().success());
        let job = Arc::new(Mutex::new(Job(child, true)));
        let revoked = Arc::new(AtomicUsize::new(0));
        let count = revoked.clone();
        let mut guard = Guard::with_reader(
            job.clone(),
            Box::new(|_| panic!("reaped PID was sampled")),
            Box::new(move || {
                count.fetch_add(1, Ordering::Relaxed);
            }),
        )
        .unwrap();
        assert!(!guard.alive() && guard.error().is_none());
        guard.check().unwrap();
        guard.stop();
        assert_eq!(revoked.load(Ordering::Relaxed), 1);
        assert!(job.lock().unwrap().0.try_wait().unwrap().unwrap().success());
    }

    #[cfg(unix)]
    #[test]
    fn retirement_and_grant_creation_cannot_cross() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            mpsc,
        };
        let child = rook_launch::spawn(c"/bin/sleep", &[c"30"], &[])
            .unwrap()
            .child;
        let job = Arc::new(Mutex::new(Job(child, true)));
        let granted = Arc::new(AtomicBool::new(false));
        let clear = granted.clone();
        let (reading, reached) = mpsc::sync_channel(1);
        let (release, held) = mpsc::sync_channel(1);
        let held = Mutex::new(held);
        let core = Arc::new(Core {
            job,
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            read: Box::new(move |_| {
                reading.send(()).unwrap();
                held.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap();
                Ok(Usage {
                    cpu_ns: CPU_NS,
                    ..usage()
                })
            }),
            retire: Box::new(move || {
                clear.store(false, Ordering::SeqCst);
            }),
        });
        let mut guard = Guard {
            core: core.clone(),
            thread: None,
        };
        let observer = std::thread::spawn(move || core.check());
        reached.recv_timeout(Duration::from_secs(2)).unwrap();
        guard
            .authorize(|| {
                granted.store(true, Ordering::SeqCst);
                release.send(()).unwrap();
                Ok(())
            })
            .unwrap();
        assert!(observer.join().unwrap().unwrap_err().contains("CPU budget"));
        assert!(!granted.load(Ordering::SeqCst));
        assert!(
            guard
                .authorize(|| {
                    granted.store(true, Ordering::SeqCst);
                    Ok(())
                })
                .is_err()
        );
        assert!(!granted.load(Ordering::SeqCst));
        guard.stop();
    }
}
