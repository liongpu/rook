//! Bounded, compile-time profile for explaining slow executions on an owned worker.
#[derive(Clone, Copy)]
pub enum WatchdogStep {
    Lock = 1,
    IdleWait,
    PreciseWait,
    WakeSignal,
    WakeTimeout,
    WakeError,
    TerminateBegin,
    TerminateEnd,
    StateAcquired,
}

#[cfg(feature = "startup-profile")]
#[derive(serde::Serialize)]
pub struct WaitSample {
    pub start_us: u64,
    pub end_us: u64,
    pub captured_us: u64,
    pub main_cpu_us: u64,
    pub main: [String; 2],
    pub watchdog: Option<[String; 2]>,
}

#[cfg(feature = "startup-profile")]
#[derive(serde::Serialize)]
pub struct WaitPolling {
    pub polls: usize,
    pub between_polls_us: [u64; 2],
    pub sampling_us: [u64; 2],
    pub stopped_us: Option<u64>,
}

#[cfg(feature = "startup-profile")]
mod enabled {
    use super::{WaitPolling, WaitSample, WatchdogStep};
    use std::{
        cell::RefCell,
        io::Write,
        sync::{
            OnceLock,
            atomic::{AtomicU64, AtomicUsize, Ordering},
        },
        time::{Instant, SystemTime, UNIX_EPOCH},
    };

    const EVENTS: usize = 24;
    const LAYOUT_EVENTS: usize = 16;
    const PHASE_EVENTS: usize = 48;
    const OUTPUT_BYTES: usize = 5400;
    const ROUTINE_LAYOUT_BYTES: usize = OUTPUT_BYTES;
    const WATCHDOG_EVENTS: usize = 16;
    const MAX_WAIT_SAMPLES: usize = 2;
    const SLOW_US: u64 = 150_000;
    const LONG_GAP_US: u64 = 40_000;
    const MARKER: &str = "__rook_execution_profile_v1__";
    static ORIGIN: OnceLock<(Instant, u128)> = OnceLock::new();
    static WRITTEN: AtomicUsize = AtomicUsize::new(0);
    static WATCHDOG_BEGIN: AtomicU64 = AtomicU64::new(0);
    static WATCHDOG_END: AtomicU64 = AtomicU64::new(0);
    static WATCHDOG_CURSOR: AtomicUsize = AtomicUsize::new(0);
    static WATCHDOG_RING: [AtomicU64; WATCHDOG_EVENTS] =
        [const { AtomicU64::new(0) }; WATCHDOG_EVENTS];

    type Event = (u64, &'static str, Option<u64>);

    struct Trace {
        kind: &'static str,
        start: u64,
        previous_us: u64,
        count: usize,
        events: [Event; EVENTS],
        layout_count: usize,
        layout_events: [Event; LAYOUT_EVENTS],
        phase_count: usize,
        phase_events: [Event; PHASE_EVENTS],
        lifecycle: bool,
        longest_gap: Option<[Event; 2]>,
        first_console_us: Option<u64>,
        waits: Vec<WaitSample>,
        wait_polling: Option<WaitPolling>,
    }

    thread_local! {
        static CURRENT: RefCell<Option<Trace>> = const { RefCell::new(None) };
    }

    fn clock() -> &'static (Instant, u128) {
        ORIGIN.get_or_init(|| {
            (
                Instant::now(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos(),
            )
        })
    }

    pub fn timestamp() -> u64 {
        clock().0.elapsed().as_micros() as u64
    }

    fn emit(row: serde_json::Value, budget: usize) {
        if crate::startup_profile::silent_probe() {
            return;
        }
        let Ok(mut bytes) = serde_json::to_vec(&row) else {
            return;
        };
        bytes.push(b'\n');
        if WRITTEN
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |written| {
                let next = written.saturating_add(bytes.len());
                (next <= budget).then_some(next)
            })
            .is_ok()
        {
            let _ = std::io::stderr().lock().write_all(&bytes);
        }
    }

    pub fn start(kind: &'static str, previous_us: u128) {
        WATCHDOG_BEGIN.store(0, Ordering::Relaxed);
        WATCHDOG_END.store(0, Ordering::Relaxed);
        CURRENT.with_borrow_mut(|slot| {
            *slot = Some(Trace {
                kind,
                start: timestamp(),
                previous_us: previous_us as u64,
                count: 0,
                events: [(0, "", None); EVENTS],
                layout_count: 0,
                layout_events: [(0, "", None); LAYOUT_EVENTS],
                phase_count: 0,
                phase_events: [(0, "", None); PHASE_EVENTS],
                lifecycle: false,
                longest_gap: None,
                first_console_us: None,
                waits: Vec::new(),
                wait_polling: None,
            });
        });
    }

    pub fn mark(name: &'static str, cpu_us: Option<u64>, layout: bool) {
        CURRENT.with_borrow_mut(|slot| {
            if let Some(trace) = slot {
                let event = (timestamp(), name, cpu_us);
                let last = trace
                    .count
                    .checked_sub(1)
                    .map_or((trace.start, "operation.start", None), |index| {
                        trace.events[index % EVENTS]
                    });
                let duration = event.0.saturating_sub(last.0);
                if duration >= LONG_GAP_US
                    && trace
                        .longest_gap
                        .is_none_or(|[start, end]| duration > end.0.saturating_sub(start.0))
                {
                    trace.longest_gap = Some([last, event]);
                }
                trace.events[trace.count % EVENTS] = event;
                trace.count += 1;
                // Retain both scroll reads and the lifecycle interval between
                // them, independently of the noisy script/control event ring.
                let lifecycle = matches!(name, "dom_ready" | "complete");
                trace.lifecycle |= lifecycle;
                if (layout
                    || lifecycle
                    || matches!(
                        name,
                        "operation.armed"
                            | "operation.disarm"
                            | "operation.disarmed"
                            | "console.written"
                            | "dom_ready.return"
                            | "dom_ready.checkpoint"
                            | "complete.return"
                            | "complete.checkpoint"
                    ))
                    && trace.phase_count < PHASE_EVENTS
                {
                    trace.phase_events[trace.phase_count] = event;
                    trace.phase_count += 1;
                }
                if layout {
                    if name == "scroll.begin" {
                        trace.layout_count = 0;
                    }
                    if trace.layout_count < LAYOUT_EVENTS {
                        trace.layout_events[trace.layout_count] = event;
                        trace.layout_count += 1;
                    }
                }
            }
        });
    }

    pub fn cpu_mark(name: &'static str, layout: bool) {
        #[cfg(target_os = "macos")]
        let cpu_us = {
            use rustix::time::{ClockId, clock_gettime};
            let ticks = clock_gettime(ClockId::ThreadCPUTime);
            Some(ticks.tv_sec as u64 * 1_000_000 + ticks.tv_nsec as u64 / 1000)
        };
        #[cfg(not(target_os = "macos"))]
        let cpu_us = None;
        mark(name, cpu_us, layout);
    }

    pub fn watchdog(ended: bool) {
        if ended {
            &WATCHDOG_END
        } else {
            &WATCHDOG_BEGIN
        }
        .store(timestamp(), Ordering::Relaxed);
    }

    pub fn watchdog_step(step: WatchdogStep) {
        // A single writer publishes a timestamp and phase in one word. The
        // runtime can take a bounded snapshot without asking the watchdog to
        // wake or acquire a lock, including after an exceptionally late wait.
        let index = WATCHDOG_CURSOR.load(Ordering::Relaxed);
        WATCHDOG_RING[index % WATCHDOG_EVENTS]
            .store((timestamp() << 4) | step as u64, Ordering::Relaxed);
        WATCHDOG_CURSOR.store(index + 1, Ordering::Release);
    }

    fn watchdog_events(start: u64, end: u64) -> Vec<(u64, &'static str)> {
        let cursor = WATCHDOG_CURSOR.load(Ordering::Acquire);
        let mut events = (cursor.saturating_sub(WATCHDOG_EVENTS)..cursor)
            .filter_map(|index| {
                let packed = WATCHDOG_RING[index % WATCHDOG_EVENTS].load(Ordering::Relaxed);
                let time = packed >> 4;
                if !(start..=end).contains(&time) {
                    return None;
                }
                let phase = match packed & 15 {
                    1 => "lock",
                    2 => "idle_wait",
                    3 => "precise_wait",
                    4 => "wake_signal",
                    5 => "wake_timeout",
                    6 => "wake_error",
                    7 => "terminate_begin",
                    8 => "terminate_end",
                    9 => "state_acquired",
                    _ => return None,
                };
                Some((time, phase))
            })
            .collect::<Vec<_>>();
        events.sort_unstable_by_key(|&(time, _)| time);
        events
    }

    pub fn console_written() {
        CURRENT.with_borrow_mut(|slot| {
            if let Some(trace) = slot {
                trace.first_console_us.get_or_insert_with(timestamp);
            }
        });
        cpu_mark("console.written", false);
    }

    pub fn note_wait(sample: WaitSample) {
        CURRENT.with_borrow_mut(|slot| {
            if let Some(trace) = slot
                && trace.waits.len() < MAX_WAIT_SAMPLES
            {
                trace.waits.push(sample);
            }
        });
    }

    pub fn note_wait_polling(polling: WaitPolling) {
        CURRENT.with_borrow_mut(|slot| {
            if let Some(trace) = slot {
                trace.wait_polling = Some(polling);
            }
        });
    }

    pub fn finish(segment_us: u128, expired: bool) {
        let trace = CURRENT.with_borrow_mut(Option::take);
        let Some(trace) = trace else {
            return;
        };
        let first = trace.count.saturating_sub(EVENTS);
        let slow = expired || segment_us >= u128::from(SLOW_US);
        let (sample, dropped_events, budget) = if slow {
            let events = (first..trace.count)
                .map(|index| trace.events[index % EVENTS])
                .collect::<Vec<_>>();
            (events, first, OUTPUT_BYTES)
        } else if trace.layout_count > 0 || trace.lifecycle {
            // Keep layout stages together even when later V8 calls fill the main ring.
            let events = trace.phase_events[..trace.phase_count].to_vec();
            (events, 0, ROUTINE_LAYOUT_BYTES)
        } else {
            return;
        };
        let (events, thread_cpu_us): (Vec<_>, Vec<_>) = sample
            .into_iter()
            .map(|(time, phase, cpu)| ((time, phase), cpu))
            .unzip();
        let watchdog_steps = if slow {
            watchdog_events(trace.start, timestamp())
        } else {
            Vec::new()
        };
        emit(
            serde_json::json!({
                "marker": MARKER, "pid": std::process::id(), "source": "worker",
                "origin_unix_ns": clock().1, "start_us": trace.start, "kind": trace.kind,
                "segment_us": segment_us, "previous_us": trace.previous_us, "expired": expired,
                "watchdog_us": [WATCHDOG_BEGIN.load(Ordering::Relaxed), WATCHDOG_END.load(Ordering::Relaxed)],
                "dropped_events": dropped_events, "events": events, "thread_cpu_us": thread_cpu_us,
                "longest_gap": trace.longest_gap,
                "first_console_us": trace.first_console_us,
                "phase_events": if slow { &trace.phase_events[..trace.phase_count] } else { &[] },
                "watchdog_steps": watchdog_steps,
                "native_waits": if slow { trace.waits.as_slice() } else { &[] },
                "native_wait_polling": if slow { trace.wait_polling.as_ref() } else { None },
            }),
            budget,
        );
    }

    pub fn broker_reply(start: u64, id: u64, kind: &'static str) {
        let end = timestamp();
        if end.saturating_sub(start) >= SLOW_US {
            emit(
                serde_json::json!({
                    "marker": MARKER, "pid": std::process::id(), "source": "broker",
                    "origin_unix_ns": clock().1, "start_us": start, "end_us": end, "id": id,
                    "kind": kind
                }),
                OUTPUT_BYTES,
            );
        }
    }
}

#[cfg(feature = "startup-profile")]
pub use enabled::{note_wait, note_wait_polling};

#[inline(always)]
pub fn timestamp() -> u64 {
    #[cfg(feature = "startup-profile")]
    return enabled::timestamp();
    #[cfg(not(feature = "startup-profile"))]
    0
}

#[inline(always)]
pub fn start(kind: &'static str, previous_us: u128) {
    #[cfg(feature = "startup-profile")]
    enabled::start(kind, previous_us);
    #[cfg(not(feature = "startup-profile"))]
    let _ = (kind, previous_us);
}

#[inline(always)]
pub fn mark(name: &'static str) {
    #[cfg(feature = "startup-profile")]
    enabled::mark(name, None, false);
    #[cfg(not(feature = "startup-profile"))]
    let _ = name;
}

#[inline(always)]
pub fn cpu_mark(name: &'static str) {
    #[cfg(feature = "startup-profile")]
    enabled::cpu_mark(name, false);
    #[cfg(not(feature = "startup-profile"))]
    let _ = name;
}

#[inline(always)]
pub fn layout_mark(name: &'static str) {
    #[cfg(feature = "startup-profile")]
    enabled::cpu_mark(name, true);
    #[cfg(not(feature = "startup-profile"))]
    let _ = name;
}

#[inline(always)]
pub fn watchdog(ended: bool) {
    #[cfg(feature = "startup-profile")]
    enabled::watchdog(ended);
    #[cfg(not(feature = "startup-profile"))]
    let _ = ended;
}

#[inline(always)]
pub fn watchdog_step(step: WatchdogStep) {
    #[cfg(feature = "startup-profile")]
    enabled::watchdog_step(step);
    #[cfg(not(feature = "startup-profile"))]
    let _ = step;
}

#[inline(always)]
pub fn console_written() {
    #[cfg(feature = "startup-profile")]
    enabled::console_written();
}

#[inline(always)]
pub fn finish(segment_us: u128, expired: bool) {
    #[cfg(feature = "startup-profile")]
    enabled::finish(segment_us, expired);
    #[cfg(not(feature = "startup-profile"))]
    let _ = (segment_us, expired);
}

#[inline(always)]
pub fn broker_reply(start: u64, id: u64, kind: &'static str) {
    #[cfg(feature = "startup-profile")]
    enabled::broker_reply(start, id, kind);
    #[cfg(not(feature = "startup-profile"))]
    let _ = (start, id, kind);
}
