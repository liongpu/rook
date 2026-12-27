use super::PipedChild;
use std::{
    ffi::{CStr, c_char},
    io,
    os::{fd::AsRawFd, unix::process::ExitStatusExt},
    process::ExitStatus,
    ptr,
};

unsafe extern "C" {
    fn malloc_zone_pressure_relief(zone: *mut libc::c_void, goal: libc::size_t) -> libc::size_t;
}

pub(super) fn release_allocator_memory() {
    // SAFETY: Passing NULL requests libmalloc to purge idle free pages across
    // all zones with goal=0 (purge as much unused memory as available).
    unsafe {
        let _ = malloc_zone_pressure_relief(ptr::null_mut(), 0);
    }
}

fn check(code: libc::c_int) -> io::Result<()> {
    match code {
        0 => Ok(()),
        error => Err(io::Error::from_raw_os_error(error)),
    }
}

struct FileActions(libc::posix_spawn_file_actions_t);
impl FileActions {
    fn new(stdio: [libc::c_int; 3]) -> io::Result<Self> {
        let mut actions = ptr::null_mut();
        // SAFETY: The SDK initializes the live output slot on success.
        check(unsafe { libc::posix_spawn_file_actions_init(&mut actions) })?;
        let mut actions = Self(actions);
        for (source, target) in
            stdio
                .into_iter()
                .zip([libc::STDIN_FILENO, libc::STDOUT_FILENO, libc::STDERR_FILENO])
        {
            // SAFETY: The actions are initialized and all source handles stay
            // open through spawn. Sources are distinct from the destinations.
            check(unsafe {
                libc::posix_spawn_file_actions_adddup2(&mut actions.0, source, target)
            })?;
        }
        // SAFETY: macOS 10.15+ accepts the live initialized actions and the
        // NUL-terminated directory. Deployment starts at macOS 13.
        check(unsafe {
            libc::posix_spawn_file_actions_addchdir_np(&mut actions.0, c"/".as_ptr())
        })?;
        Ok(actions)
    }
}
impl Drop for FileActions {
    fn drop(&mut self) {
        // SAFETY: This uniquely owned actions object was initialized once.
        unsafe { libc::posix_spawn_file_actions_destroy(&mut self.0) };
    }
}

struct Attributes(libc::posix_spawnattr_t);
impl Attributes {
    fn new() -> io::Result<Self> {
        let mut attrs = ptr::null_mut();
        // SAFETY: The SDK initializes the live output slot on success.
        check(unsafe { libc::posix_spawnattr_init(&mut attrs) })?;
        let mut attrs = Self(attrs);
        let mut defaults = 0;
        // SAFETY: defaults is a live sigset_t and SIGPIPE is a valid signal.
        if unsafe { libc::sigemptyset(&mut defaults) } != 0
            || unsafe { libc::sigaddset(&mut defaults, libc::SIGPIPE) } != 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: The initialized attributes and signal set outlive the call.
        check(unsafe { libc::posix_spawnattr_setsigdefault(&mut attrs.0, &defaults) })?;
        // The kernel closes unlisted descriptors even if another broker
        // thread just created them and has yet to mark them close-on-exec.
        let flags = libc::POSIX_SPAWN_CLOEXEC_DEFAULT | libc::POSIX_SPAWN_SETSIGDEF;
        // SAFETY: Both flags are supported by the macOS SDK and fit c_short.
        check(unsafe { libc::posix_spawnattr_setflags(&mut attrs.0, flags as libc::c_short) })?;
        Ok(attrs)
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: This uniquely owned attributes object was initialized once.
        unsafe { libc::posix_spawnattr_destroy(&mut self.0) };
    }
}

pub(super) fn spawn(
    program: &CStr,
    arguments: &[&CStr],
    environment: &[&CStr],
) -> io::Result<PipedChild> {
    if !program.to_bytes().starts_with(b"/") {
        return Err(io::Error::other("worker executable must be absolute"));
    }
    let (child_input, stdin) = io::pipe()?;
    let (stdout, child_output) = io::pipe()?;
    let (stderr, child_error) = io::pipe()?;
    let stdio = [
        child_input.as_raw_fd(),
        child_output.as_raw_fd(),
        child_error.as_raw_fd(),
    ];
    if stdio
        .into_iter()
        .chain([stdin.as_raw_fd(), stdout.as_raw_fd(), stderr.as_raw_fd()])
        .any(|fd| fd <= libc::STDERR_FILENO)
    {
        return Err(io::Error::other("broker stdio is closed"));
    }
    let actions = FileActions::new(stdio)?;
    let attrs = Attributes::new()?;
    let argv = std::iter::once(&program)
        .chain(arguments)
        .map(|arg| arg.as_ptr().cast_mut())
        .chain([ptr::null_mut::<c_char>()])
        .collect::<Vec<_>>();
    let envp = environment
        .iter()
        .map(|entry| entry.as_ptr().cast_mut())
        .chain([ptr::null_mut::<c_char>()])
        .collect::<Vec<_>>();
    let mut pid = 0;
    // SAFETY: Both vectors are NUL-terminated lists of live C strings. The
    // attributes and actions are initialized and the pipe handles stay open
    // through the synchronous spawn call. No other owner can reap this child.
    check(unsafe {
        libc::posix_spawn(
            &mut pid,
            program.as_ptr(),
            &actions.0,
            &attrs.0,
            argv.as_ptr(),
            envp.as_ptr(),
        )
    })?;
    if pid <= 0 {
        return Err(io::Error::other(
            "native launch returned an invalid child PID",
        ));
    }
    Ok(PipedChild {
        child: Child {
            pid,
            state: State::Running,
        },
        stdin,
        stdout,
        stderr,
    })
}

enum State {
    Running,
    Exited(ExitStatus),
    Lost,
}

pub struct Child {
    pid: libc::pid_t,
    state: State,
}
impl Child {
    pub fn id(&self) -> u32 {
        self.pid as u32
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.observe(libc::WNOHANG)
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.observe(0)?
            .ok_or_else(|| io::Error::other("missing owned child exit status"))
    }

    pub fn kill(&mut self) -> io::Result<()> {
        if self.try_wait()?.is_none() {
            // SAFETY: This handle exclusively reaps the positive PID returned
            // by spawn. A concurrent exit cannot recycle it before our wait.
            if unsafe { libc::kill(self.pid, libc::SIGKILL) } != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    fn observe(&mut self, options: libc::c_int) -> io::Result<Option<ExitStatus>> {
        match self.state {
            State::Exited(status) => return Ok(Some(status)),
            State::Lost => return Err(io::Error::from_raw_os_error(libc::ECHILD)),
            State::Running => {}
        }
        loop {
            let mut raw = 0;
            // SAFETY: A positive PID from our spawn selects just that child.
            // raw is a live writable wait-status slot.
            match unsafe { libc::waitpid(self.pid, &mut raw, options) } {
                0 => return Ok(None),
                pid if pid == self.pid => {
                    let status = ExitStatus::from_raw(raw);
                    self.state = State::Exited(status);
                    return Ok(Some(status));
                }
                _ => {
                    let error = io::Error::last_os_error();
                    if error.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    self.state = State::Lost;
                    return Err(error);
                }
            }
        }
    }
}
impl Drop for Child {
    fn drop(&mut self) {
        if matches!(self.state, State::Running) {
            let _ = self.kill();
            let _ = self.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn child_closes_unassigned_pipe_even_without_cloexec() {
        let (mut receiver, writer) = io::pipe().unwrap();
        // SAFETY: Both descriptors are owned by this test. Clearing the flag
        // on the private writer models a descriptor observed during creation.
        assert_eq!(
            unsafe { libc::fcntl(writer.as_raw_fd(), libc::F_SETFD, 0) },
            0
        );
        assert_eq!(
            unsafe { libc::fcntl(receiver.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) },
            0
        );
        let PipedChild {
            mut child,
            mut stdin,
            mut stdout,
            ..
        } = spawn(c"/bin/cat", &[], &[]).unwrap();
        drop(writer);
        assert!(child.try_wait().unwrap().is_none());
        assert_eq!(receiver.read(&mut [0]).unwrap(), 0);
        stdin.write_all(b"assigned stdio").unwrap();
        drop(stdin);
        assert!(child.wait().unwrap().success());
        assert_eq!(child.try_wait().unwrap(), Some(ExitStatus::from_raw(0)));
        let mut contents = String::new();
        stdout.read_to_string(&mut contents).unwrap();
        assert_eq!(contents, "assigned stdio");
    }
}
