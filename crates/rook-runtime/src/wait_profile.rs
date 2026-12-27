//! Bounded in-process wait sampling for the macOS diagnostic build.
#![allow(unsafe_code)]

use rook_protocol::execution_profile as profile;
use std::{
    ffi::{CStr, c_char, c_int},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

const INTERVAL: Duration = Duration::from_millis(8);
const FIRST_WAIT_US: u64 = 32_000;
const NEXT_WAIT_US: u64 = 64_000;
const MAX_SAMPLES: usize = 2;
const MAX_ATTEMPTS: usize = 4;
const LABEL_BYTES: usize = 64;

unsafe extern "C" {
    fn rook_profile_current_thread() -> u32;
    fn rook_profile_waiting_cpu(thread: u32) -> u64;
    fn rook_profile_wait_site(
        thread: u32,
        cpu: u64,
        pc: *mut c_char,
        lr: *mut c_char,
        capacity: usize,
    ) -> c_int;
}

pub(crate) fn current_thread() -> u32 {
    // SAFETY: The SDK returns a borrowed port for the calling pthread.
    unsafe { rook_profile_current_thread() }
}

fn waiting_cpu(thread: u32) -> Option<u64> {
    // SAFETY: Only owned engine/watchdog threads are registered. The SDK
    // checks the port on each call, including if a thread exited meanwhile.
    let value = unsafe { rook_profile_waiting_cpu(thread) };
    (value != u64::MAX).then_some(value)
}

type Labels = [[c_char; LABEL_BYTES]; 2];

fn site(thread: u32, cpu: u64) -> Option<Labels> {
    let mut pc = [0; LABEL_BYTES];
    let mut lr = [0; LABEL_BYTES];
    // SAFETY: The two output buffers are distinct and each has capacity
    // LABEL_BYTES. C validates the registered port and bounds both writes.
    let found = unsafe {
        rook_profile_wait_site(thread, cpu, pc.as_mut_ptr(), lr.as_mut_ptr(), LABEL_BYTES)
    };
    (found == 1).then_some([pc, lr])
}

fn labels(site: &Labels) -> [String; 2] {
    site.each_ref().map(|label| {
        let bytes = label.map(|byte| byte as u8);
        CStr::from_bytes_until_nul(&bytes)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    })
}

struct Sample {
    start: u64,
    end: u64,
    captured: u64,
    main_cpu: u64,
    main: Labels,
    watchdog: Option<Labels>,
}

struct Active {
    id: u64,
    main_thread: u32,
    samples: [Option<Sample>; MAX_SAMPLES],
    count: usize,
    polling: Polling,
}

struct Polling {
    last: u64,
    sampling: bool,
    stats: profile::WaitPolling,
}

impl Polling {
    fn new() -> Self {
        Self {
            last: profile::timestamp(),
            sampling: false,
            stats: profile::WaitPolling {
                polls: 0,
                between_polls_us: [0; 2],
                sampling_us: [0; 2],
                stopped_us: None,
            },
        }
    }

    fn advance(&mut self, now: u64) {
        let longest = if self.sampling {
            &mut self.stats.sampling_us
        } else {
            &mut self.stats.between_polls_us
        };
        if now.saturating_sub(self.last) > longest[1].saturating_sub(longest[0]) {
            *longest = [self.last, now];
        }
        self.last = now;
    }
}

#[derive(Default)]
struct State {
    active: Option<Active>,
    next: u64,
    shutdown: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    ready: Condvar,
}

pub(crate) struct Observer {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Observer {
    pub(crate) fn new(watchdog_thread: Arc<AtomicU32>) -> Option<Self> {
        let shared = Arc::new(Shared::default());
        let controller = shared.clone();
        let thread = std::thread::Builder::new()
            .name("rook-wait-profile".into())
            .spawn(move || observe(&controller, &watchdog_thread))
            .ok()?;
        Some(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub(crate) fn begin(&self) -> Scope<'_> {
        let main_thread = current_thread();
        let mut state = self.shared.state.lock().unwrap();
        state.next += 1;
        let id = state.next;
        state.active = Some(Active {
            id,
            main_thread,
            samples: Default::default(),
            count: 0,
            polling: Polling::new(),
        });
        drop(state);
        self.shared.ready.notify_one();
        Scope { observer: self, id }
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().shutdown = true;
        self.shared.ready.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(crate) struct Scope<'a> {
    observer: &'a Observer,
    id: u64,
}

impl Scope<'_> {
    fn take(&self) -> Option<Active> {
        let shared = &self.observer.shared;
        let result = {
            let mut state = shared.state.lock().unwrap();
            if state.active.as_ref()?.id != self.id {
                return None;
            }
            state.active.take()
        };
        shared.ready.notify_one();
        result
    }

    pub(crate) fn finish(self) {
        if let Some(mut active) = self.take() {
            if active.polling.stats.stopped_us.is_none() {
                active.polling.advance(profile::timestamp());
            }
            profile::note_wait_polling(active.polling.stats);
            for sample in active.samples.into_iter().flatten() {
                profile::note_wait(profile::WaitSample {
                    start_us: sample.start,
                    end_us: sample.end,
                    captured_us: sample.captured,
                    main_cpu_us: sample.main_cpu,
                    main: labels(&sample.main),
                    watchdog: sample.watchdog.as_ref().map(labels),
                });
            }
        }
    }
}

impl Drop for Scope<'_> {
    fn drop(&mut self) {
        self.take();
    }
}

fn observe(shared: &Shared, watchdog_thread: &AtomicU32) {
    let mut previous = 0;
    let mut attempts = 0;
    let mut waiting_since = None;
    let mut sampled_at = None;
    let mut state = shared.state.lock().unwrap();
    loop {
        let ready = |state: &State| {
            state.shutdown
                || state.active.as_ref().is_some_and(|a| {
                    a.count < MAX_SAMPLES && (a.id != previous || attempts < MAX_ATTEMPTS)
                })
        };
        state = shared.ready.wait_while(state, |s| !ready(s)).unwrap();
        if state.shutdown {
            return;
        }
        let active = state.active.as_ref().unwrap();
        let (id, main_thread) = (active.id, active.main_thread);
        if previous != id {
            previous = id;
            attempts = 0;
            waiting_since = None;
            sampled_at = None;
        }
        let (mut after, elapsed) = shared
            .ready
            .wait_timeout_while(state, INTERVAL, |s| {
                !s.shutdown && s.active.as_ref().is_some_and(|active| active.id == id)
            })
            .unwrap();
        if !elapsed.timed_out() || after.shutdown || after.active.as_ref().map(|a| a.id) != Some(id)
        {
            state = after;
            continue;
        }
        let now = profile::timestamp();
        let polling = &mut after.active.as_mut().unwrap().polling;
        polling.advance(now);
        polling.sampling = true;
        polling.stats.polls += 1;
        // Outside the lock: no Mach query or symbol lookup can keep the
        // execution thread from disarming or retiring this observation.
        drop(after);
        let mut observed = None;
        if let Some(cpu) = waiting_cpu(main_thread) {
            let (since, prior_cpu) = waiting_since.get_or_insert((now, cpu));
            if cpu != *prior_cpu {
                waiting_since = Some((now, cpu));
                sampled_at = None;
            } else if now.saturating_sub(*since) >= FIRST_WAIT_US
                && sampled_at.is_none_or(|at| now.saturating_sub(at) >= NEXT_WAIT_US)
            {
                // Limit attempts for a stable bracket even if the first query races.
                sampled_at = Some(now);
                attempts += 1;
                if let Some(main) = site(main_thread, cpu) {
                    let watchdog = watchdog_thread.load(Ordering::Acquire);
                    let watchdog = waiting_cpu(watchdog).and_then(|cpu| site(watchdog, cpu));
                    observed = Some(Sample {
                        start: *since,
                        end: now,
                        captured: profile::timestamp(),
                        main_cpu: cpu,
                        main,
                        watchdog,
                    });
                }
            }
        } else {
            waiting_since = None;
            sampled_at = None;
        }
        state = shared.state.lock().unwrap();
        if let Some(active) = state.active.as_mut().filter(|active| active.id == id) {
            if let Some(sample) = observed {
                active.samples[active.count] = Some(sample);
                active.count += 1;
            }
            let now = profile::timestamp();
            active.polling.advance(now);
            active.polling.sampling = false;
            if active.count == MAX_SAMPLES || attempts == MAX_ATTEMPTS {
                active.polling.stats.stopped_us = Some(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_owned_wait_produces_a_bounded_sample_and_finishes() {
        let observer = Observer::new(Arc::new(AtomicU32::new(0))).unwrap();
        let scope = observer.begin();
        std::thread::sleep(Duration::from_millis(350));
        let result = scope.take().unwrap();
        assert!((1..=MAX_SAMPLES).contains(&result.count));
        assert!(result.polling.stats.polls > 0);
        for sample in result.samples.into_iter().flatten() {
            assert!(sample.end >= sample.start + FIRST_WAIT_US);
            assert!(sample.watchdog.is_none());
            assert!(labels(&sample.main)[0].contains("wait"));
        }
        assert!(observer.shared.state.lock().unwrap().active.is_none());
    }
}
