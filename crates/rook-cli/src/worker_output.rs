//! Let the native resource monitor watch its worker's diagnostic pipe between samples.
use rustix::{
    event::{PollFd, PollFlags, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    io::Errno,
};
use std::{
    io::{self, Read},
    os::fd::AsFd,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

const STDERR_LIMIT: usize = 8192;

pub(crate) struct Diagnostics<Pipe: AsFd + Read> {
    pipe: Pipe,
    bytes_read: usize,
    exceeded: Arc<AtomicBool>,
    #[cfg(feature = "startup-profile")]
    trace: Vec<u8>,
}

impl<Pipe: AsFd + Read> Diagnostics<Pipe> {
    pub(crate) fn new(pipe: Pipe, exceeded: Arc<AtomicBool>) -> io::Result<Self> {
        let flags = fcntl_getfl(&pipe)?;
        fcntl_setfl(&pipe, flags | OFlags::NONBLOCK)?;
        Ok(Self {
            pipe,
            bytes_read: 0,
            exceeded,
            #[cfg(feature = "startup-profile")]
            trace: Vec::new(),
        })
    }

    // Keep the original sample deadline even if multiple small writes wake poll.
    // Returning false retires this descriptor without stopping resource sampling.
    pub(crate) fn wait_until(&mut self, deadline: Instant) -> io::Result<bool> {
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return self.drain();
            }
            let timeout =
                i32::try_from(remaining.as_nanos().div_ceil(1_000_000)).unwrap_or(i32::MAX);
            let mut descriptor = PollFd::new(&self.pipe, PollFlags::IN);
            match poll(std::slice::from_mut(&mut descriptor), timeout) {
                Ok(0) => return Ok(true),
                Ok(_) => {
                    if !self.drain()? {
                        return Ok(false);
                    }
                }
                Err(Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn drain(&mut self) -> io::Result<bool> {
        let mut scratch = [0; 1024];
        while self.bytes_read <= STDERR_LIMIT {
            // Read only one byte beyond the cap, even under a continuous flood.
            let available = scratch.len().min(STDERR_LIMIT + 1 - self.bytes_read);
            match self.pipe.read(&mut scratch[..available]) {
                Ok(0) => return Ok(false),
                Ok(read) => {
                    self.bytes_read += read;
                    #[cfg(feature = "startup-profile")]
                    if self.bytes_read <= STDERR_LIMIT {
                        self.trace.extend_from_slice(&scratch[..read]);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(true),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        self.exceeded.store(true, Ordering::Relaxed);
        Err(io::Error::other("worker IPC output limit exceeded"))
    }
}

#[cfg(feature = "startup-profile")]
impl<Pipe: AsFd + Read> Drop for Diagnostics<Pipe> {
    fn drop(&mut self) {
        let _ = self.drain();
        if self.bytes_read <= STDERR_LIMIT {
            rook_protocol::startup_profile::forward(&self.trace);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, time::Duration};

    #[test]
    fn diagnostic_cap_is_cumulative_across_monitor_waits() {
        let (stderr, mut writer) = io::pipe().unwrap();
        let exceeded = Arc::new(AtomicBool::new(false));
        let mut diagnostics = Diagnostics::new(stderr, exceeded.clone()).unwrap();
        writer.write_all(&[b'd'; STDERR_LIMIT / 2]).unwrap();
        assert!(diagnostics.wait_until(Instant::now()).unwrap());
        assert_eq!(diagnostics.bytes_read, STDERR_LIMIT / 2);
        assert!(!exceeded.load(Ordering::Relaxed));
        let error = std::thread::scope(|scope| {
            scope.spawn(|| writer.write_all(&[b'd'; STDERR_LIMIT / 2 + 1]).unwrap());
            diagnostics
                .wait_until(Instant::now() + Duration::from_secs(2))
                .unwrap_err()
        });
        assert_eq!(error.to_string(), "worker IPC output limit exceeded");
        assert!(exceeded.load(Ordering::Relaxed));
    }

    #[test]
    fn closed_diagnostics_drain_remaining_bytes_and_report_eof() {
        let (stderr, mut writer) = io::pipe().unwrap();
        let exceeded = Arc::new(AtomicBool::new(false));
        let mut diagnostics = Diagnostics::new(stderr, exceeded.clone()).unwrap();
        writer.write_all(b"last diagnostic").unwrap();
        drop(writer);
        assert!(
            !diagnostics
                .wait_until(Instant::now() + Duration::from_secs(1))
                .unwrap()
        );
        assert_eq!(diagnostics.bytes_read, b"last diagnostic".len());
        assert!(!exceeded.load(Ordering::Relaxed));
    }
}
