//! Launch a broker-owned process with exactly three inherited descriptors.
use std::{ffi::CStr, io};

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::Child;
#[cfg(not(target_os = "macos"))]
pub use std::process::Child;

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

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (program, arguments, environment);
        Err(io::Error::other(
            "isolated worker launch backend unavailable",
        ))
    }
}
