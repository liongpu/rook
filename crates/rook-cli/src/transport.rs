//! Keep client input and browser-originated work on the same broker thread.
use crate::agent::Agent;
use std::io;
pub(crate) enum Frame {
    Data(Vec<u8>),
    #[cfg(target_os = "macos")]
    Deadline,
}

#[cfg(target_os = "macos")]
pub(crate) type ClientInput = native::Input<io::Stdin>;

#[cfg(target_os = "macos")]
impl ClientInput {
    pub(crate) fn stdin() -> Result<Self, String> {
        Self::new(io::stdin()).map_err(|e| format!("initialize broker input: {e}"))
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) struct ClientInput(io::BufReader<io::Stdin>);

#[cfg(not(target_os = "macos"))]
impl ClientInput {
    pub(crate) fn stdin() -> Result<Self, String> {
        Ok(Self(io::BufReader::new(io::stdin())))
    }

    pub(crate) fn read_until(
        &mut self,
        agent: &mut Agent,
        _: Option<std::time::Instant>,
    ) -> Result<Option<Frame>, String> {
        self.read(agent).map(|f| f.map(Frame::Data))
    }

    pub(crate) fn read(&mut self, _: &mut Agent) -> Result<Option<Vec<u8>>, String> {
        rook_protocol::read_frame(&mut self.0, rook_protocol::MAX_REQUEST_BYTES)
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::{Agent, Frame, io};
    use rook_protocol::MAX_REQUEST_BYTES;
    use rustix::{
        event::{PollFd, PollFlags, poll},
        fs::{OFlags, fcntl_getfl, fcntl_setfl},
        io::{Errno, read},
    };
    use std::time::Instant;
    use std::{os::fd::AsFd, sync::Arc};

    pub(crate) struct Input<R> {
        input: R,
        reader: io::PipeReader,
        writer: Arc<io::PipeWriter>,
        scratch: [u8; 8192],
        start: usize,
        end: usize,
        partial: Vec<u8>,
    }

    impl<R: AsFd> Input<R> {
        pub(crate) fn new(input: R) -> io::Result<Self> {
            let (reader, writer) = io::pipe()?;
            fcntl_setfl(&reader, fcntl_getfl(&reader)? | OFlags::NONBLOCK)?;
            fcntl_setfl(&writer, fcntl_getfl(&writer)? | OFlags::NONBLOCK)?;
            Ok(Self {
                input,
                reader,
                writer: Arc::new(writer),
                scratch: [0; 8192],
                start: 0,
                end: 0,
                partial: Vec::new(),
            })
        }

        pub(crate) fn read(&mut self, agent: &mut Agent) -> Result<Option<Vec<u8>>, String> {
            match self.read_until(agent, None)? {
                Some(Frame::Data(data)) => Ok(Some(data)),
                Some(Frame::Deadline) => unreachable!(),
                None => Ok(None),
            }
        }
        pub(crate) fn read_until(
            &mut self,
            agent: &mut Agent,
            deadline: Option<Instant>,
        ) -> Result<Option<Frame>, String> {
            let wake = agent.frame_message_wake();
            loop {
                if deadline.is_some_and(|end| Instant::now() >= end) {
                    return Ok(Some(Frame::Deadline));
                }
                if let Some(frame) = self.next_frame()? {
                    return Ok(Some(Frame::Data(frame)));
                }
                let (input_ready, browser_ready) = {
                    let _armed = wake.arm_idle(agent.frame_message_cursor(), &self.writer);
                    self.wait(deadline)
                        .map_err(|e| format!("broker input wait: {e}"))?
                };
                if input_ready {
                    // One read can consume a fragment without waiting for its
                    // delimiter. The broker owns stdin and leaves its flags alone.
                    match read(&self.input, &mut self.scratch) {
                        Ok(0) if self.partial.is_empty() => return Ok(None),
                        Ok(0) => return Err("unterminated JSON frame".into()),
                        Ok(count) => {
                            self.start = 0;
                            self.end = count;
                        }
                        Err(Errno::INTR | Errno::AGAIN) => {}
                        Err(error) => return Err(format!("broker input read: {error}")),
                    }
                }
                if browser_ready {
                    self.drain_wake()
                        .map_err(|e| format!("broker input wake: {e}"))?;
                    agent.pump_idle_frame_messages();
                }
            }
        }

        fn next_frame(&mut self) -> Result<Option<Vec<u8>>, String> {
            let chunk = &self.scratch[self.start..self.end];
            let newline = chunk.iter().position(|&byte| byte == b'\n');
            let consumed = newline.map_or(chunk.len(), |index| index + 1);
            if self.partial.len() + consumed > MAX_REQUEST_BYTES {
                return Err("JSON frame size limit exceeded".into());
            }
            self.partial.extend_from_slice(&chunk[..consumed]);
            self.start += consumed;
            Ok(newline.map(|_| std::mem::take(&mut self.partial)))
        }

        fn wait(&self, deadline: Option<Instant>) -> io::Result<(bool, bool)> {
            let mut descriptors = [
                PollFd::new(&self.input, PollFlags::IN),
                PollFd::new(&self.reader, PollFlags::IN),
            ];
            loop {
                let ms = deadline.map_or(-1, |end| {
                    i32::try_from(
                        end.saturating_duration_since(Instant::now())
                            .as_nanos()
                            .div_ceil(1_000_000),
                    )
                    .unwrap_or(i32::MAX)
                });
                match poll(&mut descriptors, ms) {
                    Ok(_) => {
                        return Ok((
                            !descriptors[0].revents().is_empty(),
                            !descriptors[1].revents().is_empty(),
                        ));
                    }
                    Err(Errno::INTR) => continue,
                    Err(error) => return Err(error.into()),
                }
            }
        }

        fn drain_wake(&self) -> io::Result<()> {
            let mut bytes = [0; 32];
            loop {
                match read(&self.reader, &mut bytes) {
                    Err(Errno::AGAIN) => return Ok(()),
                    Ok(0) => return Err(io::Error::other("browser wake pipe closed")),
                    Ok(_) | Err(Errno::INTR) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }
}
