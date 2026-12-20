//! Monotonic, per-document bounded timer and animation tasks.
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
const MAX_ACTIVE: usize = 128;
const MAX_CREATED: u32 = 4096;
const MAX_FIRED: usize = 4096;
const FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);

#[derive(Clone)]
struct Timer {
    due: Instant,
    delay: u32,
    repeat: bool,
    nesting: u32,
    running: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Due {
    Timer { id: u32, nesting: u32 },
    Frame { id: u32, timestamp_ms: u64 },
}

#[derive(Default)]
struct Frames {
    pending: BTreeSet<u32>,
    batch: BTreeSet<u32>,
    deadline: Option<Instant>,
    timestamp_ms: u64,
    next: u32,
}

pub(super) struct Jobs {
    timers: BTreeMap<u32, Timer>,
    frames: Frames,
    origin: Instant,
    time_origin_ms: u64,
    next: u32,
    fired: usize,
    microtasks: usize,
    nesting: Option<u32>,
}

impl Default for Jobs {
    fn default() -> Self {
        Self {
            timers: BTreeMap::new(),
            frames: Frames::default(),
            origin: Instant::now(),
            time_origin_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            next: 0,
            fired: 0,
            microtasks: 0,
            nesting: None,
        }
    }
}

impl Jobs {
    fn active(&self) -> usize {
        self.timers.len() + self.frames.pending.len() + self.frames.batch.len()
    }

    pub fn schedule(&mut self, delay: u32, repeat: bool) -> Result<u32, String> {
        if self.active() >= MAX_ACTIVE || self.next >= MAX_CREATED {
            return Err("timer allocation budget exceeded".into());
        }
        let nesting = self.nesting.map_or(0, |v| v.saturating_add(1));
        let delay = if nesting > 5 { delay.max(4) } else { delay };
        self.next += 1;
        self.timers.insert(
            self.next,
            Timer {
                due: Instant::now() + Duration::from_millis(u64::from(delay)),
                delay,
                repeat,
                nesting,
                running: false,
            },
        );
        Ok(self.next)
    }

    pub fn request_frame(&mut self, now: Instant) -> Result<u32, String> {
        if self.active() >= MAX_ACTIVE || self.frames.next >= MAX_CREATED {
            return Err("animation frame allocation budget exceeded".into());
        }
        self.frames.next += 1;
        self.frames.pending.insert(self.frames.next);
        self.frames.deadline.get_or_insert(now + FRAME_INTERVAL);
        Ok(self.frames.next)
    }

    pub fn cancel_frame(&mut self, id: u32) {
        self.frames.batch.remove(&id);
        self.frames.pending.remove(&id);
        if self.frames.pending.is_empty() {
            self.frames.deadline = None;
        }
    }

    pub fn now_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }

    pub fn time_origin_ms(&self) -> u64 {
        self.time_origin_ms
    }

    pub fn next_delay(&self) -> Option<Duration> {
        if !self.frames.batch.is_empty() {
            return Some(Duration::ZERO);
        }
        self.timers
            .values()
            .filter(|timer| !timer.running)
            .map(|timer| timer.due)
            .chain(self.frames.deadline)
            .min()
            .map(|due| due.saturating_duration_since(Instant::now()))
    }
    pub fn clear(&mut self, id: u32) {
        self.timers.remove(&id);
    }
    fn pop_due(&mut self, now: Instant) -> Result<Option<Due>, String> {
        let selected = self
            .timers
            .iter()
            .filter(|(_, timer)| !timer.running && timer.due <= now)
            .min_by_key(|(id, timer)| (timer.due, **id))
            .map(|(&id, timer)| (id, timer.clone()));
        if self.frames.batch.is_empty()
            && self.frames.deadline.is_some_and(|deadline| {
                deadline <= now
                    && selected
                        .as_ref()
                        .is_none_or(|(_, timer)| deadline <= timer.due)
            })
        {
            self.frames.deadline = None;
            self.frames.timestamp_ms = now.duration_since(self.origin).as_millis() as u64;
            std::mem::swap(&mut self.frames.pending, &mut self.frames.batch);
        }
        if let Some(id) = self.frames.batch.pop_first() {
            self.charge_execution()?;
            return Ok(Some(Due::Frame {
                id,
                timestamp_ms: self.frames.timestamp_ms,
            }));
        }
        let Some((id, timer)) = selected else {
            return Ok(None);
        };
        self.charge_execution()?;
        self.nesting = Some(timer.nesting);
        if timer.repeat {
            self.timers.get_mut(&id).unwrap().running = true;
        } else {
            self.timers.remove(&id);
        }
        Ok(Some(Due::Timer {
            id,
            nesting: timer.nesting,
        }))
    }

    fn charge_execution(&mut self) -> Result<(), String> {
        if self.fired >= MAX_FIRED {
            return Err("scheduled callback execution budget exceeded".into());
        }
        self.fired += 1;
        Ok(())
    }

    fn finish_timer(&mut self, id: u32, nesting: u32) {
        self.nesting = None;
        if let Some(timer) = self.timers.get_mut(&id) {
            timer.nesting = nesting.saturating_add(1);
            if timer.nesting > 5 {
                timer.delay = timer.delay.max(4);
            }
            timer.due = Instant::now() + Duration::from_millis(u64::from(timer.delay));
            timer.running = false;
        }
    }
    pub fn charge_microtask(&mut self) -> Result<(), String> {
        if self.microtasks >= MAX_CREATED as usize {
            return Err("queueMicrotask allocation budget exceeded".into());
        }
        self.microtasks += 1;
        Ok(())
    }
}

impl super::Engine {
    pub(super) fn pump_ready(&mut self) -> Result<(), String> {
        if !self.page {
            return Ok(());
        }
        if self.deliver_intersections()? {
            return Ok(());
        }
        self.host.borrow_mut().sync_sheets()?;
        let scroll_events = std::mem::take(&mut self.host.borrow_mut().scrolls.pending);
        for node in scroll_events {
            if node == 0 || self.host.borrow().document.connected(node) {
                self.script_event(node, "scroll")?;
            }
        }
        for _ in 0..128 {
            let event = { self.host.borrow_mut().sheets.events.pop_front() };
            let Some((node, ok)) = event else {
                break;
            };
            self.script_event(node, if ok { "style_load" } else { "style_error" })?;
            self.host.borrow_mut().sync_sheets()?;
        }
        for _ in 0..128 {
            let event = { self.host.borrow_mut().images.next_event() };
            let Some((node, kind)) = event else {
                break;
            };
            self.script_event(node, kind)?;
        }
        loop {
            let error = { self.host.borrow_mut().scripts.errors.pop_front() };
            let Some((node, error)) = error else {
                break;
            };
            self.host
                .borrow_mut()
                .warn(format!("External script failed: {error}"));
            self.script_event(node, "script_error")?;
        }
        self.pump_modules(None)?;
        self.drain_ordered_scripts()?;
        self.advance_background_load()?;
        self.maybe_complete_document()?;
        for _ in 0..128 {
            if self.has_navigation() {
                return Ok(());
            }
            let due = { self.host.borrow_mut().jobs.pop_due(Instant::now())? };
            let Some(due) = due else {
                return self.host.borrow_mut().sample_intersections();
            };
            let (kind, id, value) = match due {
                Due::Timer { id, .. } => ("timer", id, String::new()),
                Due::Frame { id, timestamp_ms } => {
                    ("animation_frame", id, timestamp_ms.to_string())
                }
            };
            let result = super::call_control(
                &mut self.isolate,
                &self.context,
                self.lifecycle.as_ref().ok_or("missing page controller")?,
                kind,
                id as usize,
                &value,
            );
            if let Due::Timer { id, nesting } = due {
                self.host.borrow_mut().jobs.finish_timer(id, nesting);
            }
            result?;
            // The control call checkpoints microtasks. Other background work
            // waits for the current animation frame to finish dispatching.
            if !self.host.borrow().jobs.frames.batch.is_empty() {
                continue;
            }
            self.host.borrow_mut().sync_sheets()?;
            self.pump_modules(None)?;
            self.drain_ordered_scripts()?;
            self.advance_background_load()?;
            self.maybe_complete_document()?;
        }
        if self
            .host
            .borrow()
            .jobs
            .next_delay()
            .is_some_and(|delay| delay.is_zero())
        {
            Err("scheduled tasks per operation limit exceeded".into())
        } else {
            self.host.borrow_mut().sample_intersections()
        }
    }
}

pub(super) fn queue_microtask(
    scope: &mut v8::PinScope,
    args: v8::FunctionCallbackArguments,
    _: v8::ReturnValue,
) {
    let Ok(function) = v8::Local::<v8::Function>::try_from(args.get(0)) else {
        super::dom::fail(scope, "queueMicrotask requires a function");
        return;
    };
    let Some(host) = scope.get_slot::<super::dom::HostSlot>().cloned() else {
        scope.terminate_execution();
        return;
    };
    let result = { host.borrow_mut().jobs.charge_microtask() };
    if let Err(error) = result {
        host.borrow_mut().quota_error = Some(error);
        scope.terminate_execution();
        return;
    }
    scope.enqueue_microtask(function);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_batch_can_cancel_and_defers_new_callbacks() {
        let mut jobs = Jobs::default();
        let start = jobs.origin;
        let first = jobs.request_frame(start).unwrap();
        let canceled = jobs.request_frame(start).unwrap();
        let last = jobs.request_frame(start).unwrap();
        let frame = start + FRAME_INTERVAL;
        assert_eq!(jobs.pop_due(start).unwrap(), None);
        assert_eq!(
            jobs.pop_due(frame).unwrap(),
            Some(Due::Frame {
                id: first,
                timestamp_ms: 16
            })
        );

        jobs.cancel_frame(canceled);
        let next = jobs.request_frame(frame).unwrap();
        assert_eq!(
            jobs.pop_due(frame + Duration::from_millis(3)).unwrap(),
            Some(Due::Frame {
                id: last,
                timestamp_ms: 16
            })
        );
        assert_eq!(jobs.pop_due(frame).unwrap(), None);
        assert_eq!(
            jobs.pop_due(frame + FRAME_INTERVAL).unwrap(),
            Some(Due::Frame {
                id: next,
                timestamp_ms: 33
            })
        );
        assert_eq!(jobs.next_delay(), None);
    }

    #[test]
    fn timers_and_frames_share_active_budget_and_keep_separate_ids() {
        let mut jobs = Jobs::default();
        let timer = jobs.schedule(60_000, false).unwrap();
        for _ in 1..MAX_ACTIVE {
            jobs.request_frame(jobs.origin).unwrap();
        }
        assert!(jobs.request_frame(jobs.origin).is_err());
        assert!(jobs.schedule(0, false).is_err());
        jobs.cancel_frame(timer);
        assert!(jobs.timers.contains_key(&timer));
        let replacement = jobs.request_frame(jobs.origin).unwrap();
        jobs.clear(timer);
        assert!(jobs.frames.pending.contains(&replacement));
    }
}
