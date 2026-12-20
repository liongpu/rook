//! Public SDK kqueue/kevent64 only. No page data, pointers, IO grants or QoS.
use std::{
    ffi::{c_int, c_uint, c_void},
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    time::Instant,
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Event {
    ident: u64,
    filter: i16,
    flags: u16,
    fflags: u32,
    data: i64,
    udata: u64,
    ext: [u64; 2],
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn descriptor_is_owned_and_close_on_exec() {
        let queue = Queue::new().unwrap();
        // SAFETY: F_GETFD=1 reads flags of this still-owned descriptor.
        assert_eq!(unsafe { fcntl(queue.0.as_raw_fd(), 1) } & 1, 1);
    }

    #[test]
    fn notification_before_arming_and_cancelled_timer_do_not_break_next_wait() {
        let queue = Queue::new().unwrap();
        queue.notify().unwrap();
        queue.wait(Instant::now() + Duration::from_secs(1)).unwrap();
        let delay = Duration::from_millis(1);
        let begin = Instant::now();
        queue.wait(begin + delay).unwrap();
        assert!(begin.elapsed() >= delay);
    }
}
const _: () = assert!(std::mem::size_of::<Event>() == 48);
const _: () = assert!(std::mem::align_of::<Event>() == 8);
const USER: i16 = -10;
const TIMER: i16 = -7;
const ADD: u16 = 1;
const DELETE: u16 = 2;
const ONESHOT: u16 = 16;
const CLEAR: u16 = 32;
const ERROR: u16 = 0x4000;
const NANOSECONDS: u32 = 4;
const CRITICAL: u32 = 32;
const TRIGGER: u32 = 0x0100_0000;

#[link(name = "System")]
unsafe extern "C" {
    fn kqueue() -> c_int;
    fn fcntl(fd: c_int, command: c_int, ...) -> c_int;
    fn kevent64(
        fd: c_int,
        changes: *const Event,
        count: c_int,
        events: *mut Event,
        capacity: c_int,
        flags: c_uint,
        timeout: *const c_void,
    ) -> c_int;
}

pub(super) struct Queue(OwnedFd);
impl Queue {
    pub fn new() -> io::Result<Self> {
        // SAFETY: kqueue has no inputs and returns a new owned descriptor or-1.
        let raw = unsafe { kqueue() };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: raw is a newly-created, uniquely-owned descriptor. OwnedFd
        // closes it on every subsequent error/drop; no raw handle is exported.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        // SAFETY: F_SETFD=2 takes an int FD_CLOEXEC=1. Only this owned FD changes.
        if unsafe { fcntl(fd.as_raw_fd(), 2, 1 as c_int) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let queue = Self(fd);
        queue.change(Event {
            ident: 1,
            filter: USER,
            flags: ADD | CLEAR,
            ..Event::default()
        })?;
        Ok(queue)
    }
    fn change(&self, event: Event) -> io::Result<()> {
        for _ in 0..8 {
            // SAFETY: one live aligned48B input, no output or timeout buffers.
            // Native calls may run concurrently, with fixed distinct IDs for
            // user notifications and the receiver-only timer.
            let result = unsafe {
                kevent64(
                    self.0.as_raw_fd(),
                    &event,
                    1,
                    std::ptr::null_mut(),
                    0,
                    0,
                    std::ptr::null(),
                )
            };
            if result == 0 {
                return Ok(());
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
        Err(io::Error::other(
            "native wake update repeatedly interrupted",
        ))
    }
    pub fn notify(&self) -> io::Result<()> {
        self.change(Event {
            ident: 1,
            filter: USER,
            fflags: TRIGGER,
            ..Event::default()
        })
    }
    fn cancel(&self) -> io::Result<()> {
        match self.change(Event {
            ident: 2,
            filter: TIMER,
            flags: DELETE,
            ..Event::default()
        }) {
            // A fired one-shot timer has already been removed by the kernel.
            Err(error) if error.raw_os_error() == Some(2) => Ok(()),
            result => result,
        }
    }
    pub fn wait(&self, deadline: Instant) -> io::Result<()> {
        let delay = deadline.saturating_duration_since(Instant::now());
        if delay.is_zero() {
            return Ok(());
        }
        if delay > super::MAX_PRECISE_WAIT {
            return Err(io::Error::other("native precise wait exceeds2s"));
        }
        self.change(Event {
            ident: 2,
            filter: TIMER,
            flags: ADD | ONESHOT,
            fflags: NANOSECONDS | CRITICAL,
            data: i64::try_from(delay.as_nanos())
                .map_err(|_| io::Error::other("native timer duration overflow"))?,
            ..Event::default()
        })?;
        let result = (|| {
            loop {
                if Instant::now() >= deadline {
                    return Ok(());
                }
                let mut events = [Event::default(); 2];
                // SAFETY: no input buffers, two live aligned48B output slots,
                // capacity2 and null timeout. The registered finite timer or
                // fixed user event wakes this call. No OS pointer is returned.
                let count = unsafe {
                    kevent64(
                        self.0.as_raw_fd(),
                        std::ptr::null(),
                        0,
                        events.as_mut_ptr(),
                        2,
                        0,
                        std::ptr::null(),
                    )
                };
                if count < 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    return Err(error);
                }
                if !(1..=2).contains(&count) {
                    return Err(io::Error::other("invalid native wake count"));
                }
                for event in &events[..count as usize] {
                    if event.flags & ERROR != 0
                        || !matches!((event.ident, event.filter), (1, USER) | (2, TIMER))
                    {
                        return Err(io::Error::other("invalid native wake event"));
                    }
                }
                return Ok(());
            }
        })();
        let cancelled = self.cancel();
        result.and(cancelled)
    }
}
