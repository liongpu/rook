//! Launch a broker-owned process with exactly three inherited descriptors.
use std::{ffi::CStr, io};

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod linux;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos;
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::Child;
#[cfg(target_os = "macos")]
pub use macos::Child;
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub use std::process::Child;
#[cfg(target_os = "windows")]
pub use windows::Child;

pub struct PipedChild {
    pub child: Child,
    pub stdin: io::PipeWriter,
    pub stdout: io::PipeReader,
    pub stderr: io::PipeReader,
}

/// Run a trusted absolute executable using the supplied complete environment
/// and the root working directory. The child receives only its stdio pipes.
pub fn spawn(program: &CStr, arguments: &[&CStr], environment: &[&CStr]) -> io::Result<PipedChild> {
    #[cfg(target_os = "macos")]
    return macos::spawn(program, arguments, environment);

    #[cfg(target_os = "linux")]
    return linux::spawn(program, arguments, environment);

    #[cfg(target_os = "windows")]
    return windows::spawn(program, arguments, environment);

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = (program, arguments, environment);
        Err(io::Error::other(
            "isolated worker launch backend unavailable",
        ))
    }
}

/// Ask the platform allocator to return idle freed pages to the OS after
/// document transitions or session teardown. No effect on live allocations.
pub fn release_allocator_memory() {
    #[cfg(target_os = "macos")]
    macos::release_allocator_memory();
    #[cfg(target_os = "linux")]
    linux::release_allocator_memory();
}

#[cfg(target_os = "windows")]
pub fn read_bootstrap_prefix(
    pipe: &mut io::PipeReader,
    expected: &[u8],
    timeout: std::time::Duration,
) -> Result<(), String> {
    windows::read_exact_prefix(pipe, expected, timeout)
}

#[cfg(target_os = "windows")]
pub fn fill_random(buf: &mut [u8]) -> io::Result<()> {
    windows::fill_random(buf)
}
