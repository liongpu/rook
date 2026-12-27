//! Public SDK kqueue/kevent64 only. No page data, pointers, IO grants or QoS.
use std::{
    ffi::{c_int, c_long, c_uint},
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

#[repr(C)]
struct Timeout {
    tv_sec: c_long,
    tv_nsec: c_long,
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

    #[test]
    fn receive_exits_at_the_cutoff_on_a_queue_without_a_timer_event() {
        let queue = Queue::new().unwrap();
        let deadline = Instant::now() + Duration::from_millis(5);
        std::thread::scope(|scope| {
            let (send, receive) = std::sync::mpsc::channel();
            let queue_ref = &queue;
            scope.spawn(move || {
                let result = queue_ref.receive_until(deadline);
                send.send((Instant::now(), result)).unwrap();
            });
            let observed = receive.recv_timeout(Duration::from_secs(1));
            if observed.is_err() {
                queue.notify().unwrap();
            }
            let (end, result) =
                observed.expect("empty queue did not return at the finite receive cutoff");
            result.unwrap();
            assert!(end >= deadline);
        });
    }
}
const _: () = assert!(std::mem::size_of::<Event>() == 48);
const _: () = assert!(std::mem::align_of::<Event>() == 8);
const _: () = assert!(std::mem::size_of::<Timeout>() == 16);
const _: () = assert!(std::mem::align_of::<Timeout>() == 8);
const _: () = assert!(std::mem::offset_of!(Timeout, tv_nsec) == 8);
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
        timeout: *const Timeout,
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
        let result = self.receive_until(deadline);
        let cancelled = self.cancel();
        result.and(cancelled)
    }

    fn receive_until(&self, deadline: Instant) -> io::Result<()> {
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(());
            }
            let timeout = Timeout {
                tv_sec: c_long::try_from(remaining.as_secs())
                    .map_err(|_| io::Error::other("native receive duration overflow"))?,
                tv_nsec: c_long::from(remaining.subsec_nanos()),
            };
            let mut events = [Event::default(); 2];
            // SAFETY: no input events, two live aligned 48-byte output slots
            // and one live Darwin timespec. The syscall can also time out
            // when the one-shot filter does not deliver its event.
            let count = unsafe {
                kevent64(
                    self.0.as_raw_fd(),
                    std::ptr::null(),
                    0,
                    events.as_mut_ptr(),
                    2,
                    0,
                    &timeout,
                )
            };
            if count < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            if count == 0 {
                // A zero-event timeout still goes through the monotonic check.
                continue;
            }
            if count > 2 {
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
    }
}
