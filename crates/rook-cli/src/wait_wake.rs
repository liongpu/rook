//! Coalesced broker wakeups for a single numbered worker wait.
use crate::wire;
use rook_protocol::{WorkerCommand, WorkerInput, emit_worker_input};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub(crate) struct WaitWake(Arc<Mutex<WakeState>>);

#[derive(Default)]
struct WakeState {
    completed: u64,
    armed: Option<(u64, wire::Sender)>,
    #[cfg(target_os = "macos")]
    idle: Option<Arc<std::io::PipeWriter>>,
}

impl WakeState {
    fn signal(&mut self) {
        if let Some((wait_id, writer)) = self.armed.take() {
            let _ = emit_worker_input(
                WorkerInput {
                    id: None,
                    command: WorkerCommand::WakeWait { wait_id },
                },
                |bytes, _| writer.try_send(bytes),
            );
        }
        #[cfg(target_os = "macos")]
        self.signal_idle();
    }

    #[cfg(target_os = "macos")]
    fn signal_idle(&mut self) {
        if let Some(pipe) = self.idle.take() {
            // A full nonblocking pipe already has a readable wake byte.
            while rustix::io::write(&*pipe, b"w") == Err(rustix::io::Errno::INTR) {}
        }
    }
}

impl WaitWake {
    pub(crate) fn completed(&self) -> u64 {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).completed
    }

    pub(crate) fn notify(&self) {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        state.completed += 1;
        state.signal();
    }

    // Arm only after enqueuing the numbered wait. The completion count also
    // covers an event that arrived between checking work and enqueuing the wait.
    pub(crate) fn arm(&self, observed: u64, id: u64, writer: &wire::Sender) -> ArmedWaitWake<'_> {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        state.armed = Some((id, writer.clone()));
        if state.completed != observed {
            state.signal();
        }
        ArmedWaitWake(&self.0)
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn arm_idle(
        &self,
        consumed: u64,
        pipe: &Arc<std::io::PipeWriter>,
    ) -> ArmedIdleWake<'_> {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        state.idle = Some(pipe.clone());
        if state.completed != consumed {
            state.signal_idle();
        }
        ArmedIdleWake(&self.0)
    }
}

pub(crate) struct ArmedWaitWake<'a>(&'a Mutex<WakeState>);

impl Drop for ArmedWaitWake<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).armed = None;
    }
}

#[cfg(target_os = "macos")]
pub(crate) struct ArmedIdleWake<'a>(&'a Mutex<WakeState>);

#[cfg(target_os = "macos")]
impl Drop for ArmedIdleWake<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).idle = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn idle_wakes_cover_pre_arm_events_and_coalesce_until_rearmed() {
        let wake = WaitWake::default();
        let (reader, writer) = std::io::pipe().unwrap();
        let flags = rustix::fs::fcntl_getfl(&reader).unwrap();
        rustix::fs::fcntl_setfl(&reader, flags | rustix::fs::OFlags::NONBLOCK).unwrap();
        let writer = Arc::new(writer);
        let before = wake.completed();
        wake.notify();
        let mut bytes = [0; 4];
        {
            let _armed = wake.arm_idle(before, &writer);
            wake.notify();
            assert_eq!(rustix::io::read(&reader, &mut bytes).unwrap(), 1);
            assert_eq!(
                rustix::io::read(&reader, &mut bytes),
                Err(rustix::io::Errno::AGAIN)
            );
        }
        {
            let _armed = wake.arm_idle(wake.completed(), &writer);
            assert_eq!(
                rustix::io::read(&reader, &mut bytes),
                Err(rustix::io::Errno::AGAIN)
            );
            wake.notify();
            wake.notify();
            assert_eq!(rustix::io::read(&reader, &mut bytes).unwrap(), 1);
        }
        wake.notify();
        assert_eq!(
            rustix::io::read(&reader, &mut bytes),
            Err(rustix::io::Errno::AGAIN)
        );
    }

    #[test]
    fn initial_load_wakes_cover_pre_arm_completion_and_retire_with_the_wait() {
        let load = WaitWake::default();
        let (writer, worker) = wire::channel(8);
        let checked = load.completed();
        load.notify();
        {
            let _armed = load.arm(checked, 7, &writer);
            load.notify();
        }
        {
            let _retired = load.arm(load.completed(), 8, &writer);
        }
        load.notify();
        {
            let _armed = load.arm(load.completed(), 9, &writer);
            load.notify();
            load.notify();
        }
        drop(writer);
        let mut ids = Vec::new();
        while let Ok(frame) = worker.recv() {
            let envelope: WorkerInput = serde_json::from_slice(&frame.bytes).unwrap();
            assert!(envelope.id.is_none());
            let WorkerCommand::WakeWait { wait_id } = envelope.command else {
                panic!("unexpected worker input");
            };
            ids.push(wait_id);
        }
        assert_eq!(ids, [7, 9]);
    }
}
