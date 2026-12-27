//! Windows worker-side sandbox attestation and non-interactive error mode.
#![cfg(target_os = "windows")]

use std::{ffi::c_void, io, ptr};

type Handle = *mut c_void;
const SEM_FAILCRITICALERRORS: u32 = 0x0001;
const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
const SEM_NOOPENFILEERRORBOX: u32 = 0x8000;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetErrorMode(mode: u32) -> u32;
    fn GetCurrentProcess() -> Handle;
    fn IsProcessInJob(process: Handle, job: Handle, result: *mut i32) -> i32;
}

pub fn apply_windows_sandbox() -> Result<(), String> {
    // Prevent crash/missing-DLL modal dialogs from blocking headless workers.
    unsafe {
        let _ =
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    }
    // Verify the broker launched this worker inside a Windows Job Object.
    let mut in_job: i32 = 0;
    if unsafe { IsProcessInJob(GetCurrentProcess(), ptr::null_mut(), &mut in_job) } == 0 {
        return Err(format!(
            "Windows IsProcessInJob check failed: {}",
            io::Error::last_os_error()
        ));
    }
    if in_job == 0 {
        return Err("Windows worker refused to run outside a broker Job Object".into());
    }
    Ok(())
}
