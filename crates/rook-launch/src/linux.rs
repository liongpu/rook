//! Isolated Linux worker launch via `posix_spawn` with closed extra FDs and
//! root working directory (`/`), matching `macos.rs` semantics.
use super::PipedChild;
use std::{
    ffi::{CStr, c_char},
    io,
    os::{fd::AsRawFd, unix::process::ExitStatusExt},
    process::ExitStatus,
    ptr,
};

pub(super) fn release_allocator_memory() {
    // On glibc/musl, malloc_trim(0) is optional; safe no-op keeps portability.
}

fn check(code: libc::c_int) -> io::Result<()> {
    match code {
        0 => Ok(()),
        error => Err(io::Error::from_raw_os_error(error)),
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

    let mut actions: libc::posix_spawn_file_actions_t = unsafe { std::mem::zeroed() };
    check(unsafe { libc::posix_spawn_file_actions_init(&mut actions) })?;
    let mut init_ok = true;
    for (source, target) in
        stdio
            .into_iter()
            .zip([libc::STDIN_FILENO, libc::STDOUT_FILENO, libc::STDERR_FILENO])
    {
        if check(unsafe { libc::posix_spawn_file_actions_adddup2(&mut actions, source, target) })
            .is_err()
        {
            init_ok = false;
            break;
        }
    }
    // Close all open FDs > stderr inside the child (enumerating /proc/self/fd)
    // alongside explicit pipe FDs so no broker sockets or profile files leak.
    let mut to_close = vec![
        stdin.as_raw_fd(),
        stdout.as_raw_fd(),
        stderr.as_raw_fd(),
        child_input.as_raw_fd(),
        child_output.as_raw_fd(),
        child_error.as_raw_fd(),
    ];
    if let Ok(entries) = std::fs::read_dir("/proc/self/fd") {
        for entry in entries.flatten() {
            if let Some(fd) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.parse::<libc::c_int>().ok())
                && fd > libc::STDERR_FILENO
                && !to_close.contains(&fd)
            {
                to_close.push(fd);
            }
        }
    }
    for fd in to_close {
        if fd > libc::STDERR_FILENO {
            let _ = unsafe { libc::posix_spawn_file_actions_addclose(&mut actions, fd) };
        }
    }
    let mut attrs: libc::posix_spawnattr_t = unsafe { std::mem::zeroed() };
    let attrs_ok = check(unsafe { libc::posix_spawnattr_init(&mut attrs) }).is_ok();
    if !init_ok || !attrs_ok {
        unsafe {
            libc::posix_spawn_file_actions_destroy(&mut actions);
            if attrs_ok {
                libc::posix_spawnattr_destroy(&mut attrs);
            }
        }
        return Err(io::Error::other("failed to initialize Linux posix_spawn"));
    }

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
    let spawn_res = check(unsafe {
        libc::posix_spawn(
            &mut pid,
            program.as_ptr(),
            &actions,
            &attrs,
            argv.as_ptr(),
            envp.as_ptr(),
        )
    });
    unsafe {
        libc::posix_spawn_file_actions_destroy(&mut actions);
        libc::posix_spawnattr_destroy(&mut attrs);
    }
    spawn_res?;
    if pid <= 0 {
        return Err(io::Error::other(
            "Linux launch returned an invalid child PID",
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
}

pub struct Child {
    pid: libc::pid_t,
    state: State,
}

impl Child {
    pub fn id(&self) -> u32 {
        u32::try_from(self.pid).expect("positive child PID")
    }

    pub fn kill(&mut self) -> io::Result<()> {
        if matches!(self.state, State::Exited(_)) {
            return Ok(());
        }
        if unsafe { libc::kill(self.pid, libc::SIGKILL) } == 0 {
            Ok(())
        } else {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::ESRCH) {
                Ok(())
            } else {
                Err(error)
            }
        }
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if let State::Exited(status) = self.state {
            return Ok(Some(status));
        }
        let mut status = 0;
        let result = unsafe { libc::waitpid(self.pid, &mut status, libc::WNOHANG) };
        if result == 0 {
            Ok(None)
        } else if result == self.pid {
            let status = ExitStatus::from_raw(status);
            self.state = State::Exited(status);
            Ok(Some(status))
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        if let State::Exited(status) = self.state {
            return Ok(status);
        }
        loop {
            let mut status = 0;
            let result = unsafe { libc::waitpid(self.pid, &mut status, 0) };
            if result == self.pid {
                let status = ExitStatus::from_raw(status);
                self.state = State::Exited(status);
                return Ok(status);
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
}
