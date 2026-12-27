//! Process-local limits applied before readiness or page input.
use std::io;

unsafe extern "C" {
    fn malloc_zone_pressure_relief(zone: *mut libc::c_void, goal: libc::size_t) -> libc::size_t;
}

pub(super) fn release_allocator_memory() {
    // SAFETY: Passing NULL with goal=0 asks libmalloc to return idle freed
    // pages across zones without affecting any live allocations.
    unsafe {
        let _ = malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

pub(super) fn cpu_limits() -> io::Result<libc::rlimit> {
    let mut limits = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: the pointer refers to a live output struct for RLIMIT_CPU.
    if unsafe { libc::getrlimit(libc::RLIMIT_CPU, &mut limits) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(limits)
}

pub(super) fn apply() -> io::Result<()> {
    let actual = cpu_limits()?;
    let ceiling = rook_protocol::WORKER_CPU_CEILING_SECONDS;
    if actual.rlim_cur > ceiling || actual.rlim_max > ceiling {
        let limit = libc::rlimit {
            rlim_cur: actual.rlim_cur.min(ceiling),
            rlim_max: actual.rlim_max.min(ceiling),
        };
        // SAFETY: setrlimit reads a live struct. This only lowers this process's
        // CPU settings, including when the trusted parent imposed a stricter cap.
        if unsafe { libc::setrlimit(libc::RLIMIT_CPU, &limit) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    // The fallback must still terminate a worker launched by a process
    // that changed its CPU-limit signal disposition or mask.
    let mut cpu_signal = 0;
    // SAFETY: these calls act on this process/thread. The signal set is a
    // live local value and initialized before use by pthread_sigmask.
    unsafe {
        if libc::signal(libc::SIGXCPU, libc::SIG_DFL) == libc::SIG_ERR
            || libc::sigemptyset(&mut cpu_signal) != 0
            || libc::sigaddset(&mut cpu_signal, libc::SIGXCPU) != 0
        {
            return Err(io::Error::last_os_error());
        }
        let error = libc::pthread_sigmask(libc::SIG_UNBLOCK, &cpu_signal, std::ptr::null_mut());
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error));
        }
    }
    Ok(())
}
