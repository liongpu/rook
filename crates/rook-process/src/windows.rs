//! Read-only Windows process usage via Win32 kernel32 APIs.
use std::{ffi::c_void, io};

type Handle = *mut c_void;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const STILL_ACTIVE: u32 = 259;

#[repr(C)]
#[derive(Default)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn as_u64(&self) -> u64 {
        (u64::from(self.high) << 32) | u64::from(self.low)
    }
}

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetProcessTimes(
        process: Handle,
        creation: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
    fn K32GetProcessMemoryInfo(
        process: Handle,
        counters: *mut ProcessMemoryCounters,
        cb: u32,
    ) -> i32;
    fn GetExitCodeProcess(process: Handle, exit_code: *mut u32) -> i32;
}

pub(super) struct RawUsage {
    pub start: u64,
    pub cpu_ns: u64,
    pub resident_bytes: u64,
    pub peak_footprint_bytes: u64,
    pub exited: bool,
}

struct OwnedHandle(Handle);
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: self.0 is a live handle returned by OpenProcess.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub(super) fn read(pid: u32) -> io::Result<RawUsage> {
    // SAFETY: OpenProcess queries a read-only limited-information handle.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let handle = OwnedHandle(raw);

    let mut creation = FileTime::default();
    let mut exit = FileTime::default();
    let mut kernel = FileTime::default();
    let mut user = FileTime::default();
    // SAFETY: handle is valid; pointers refer to live stack FileTime structs.
    if unsafe { GetProcessTimes(handle.0, &mut creation, &mut exit, &mut kernel, &mut user) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let start = creation.as_u64();
    if start == 0 {
        return Err(io::Error::other("process usage has no birth identity"));
    }
    // Windows FILETIME ticks are 100 nanoseconds each.
    let cpu_100ns = u128::from(kernel.as_u64()) + u128::from(user.as_u64());
    let cpu_ns = u64::try_from(cpu_100ns * 100)
        .map_err(|_| io::Error::other("process CPU counter overflow"))?;

    let mut mem = ProcessMemoryCounters {
        cb: u32::try_from(std::mem::size_of::<ProcessMemoryCounters>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: handle is valid; mem.cb matches size_of::<ProcessMemoryCounters>().
    if unsafe { K32GetProcessMemoryInfo(handle.0, &mut mem, mem.cb) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut exit_code: u32 = STILL_ACTIVE;
    // SAFETY: handle is valid; exit_code is a live u32 out pointer.
    let exited = if unsafe { GetExitCodeProcess(handle.0, &mut exit_code) } != 0 {
        exit_code != STILL_ACTIVE
    } else {
        false
    };
    let resident_bytes = mem.working_set_size as u64;
    let peak_footprint_bytes = (mem.peak_working_set_size as u64).max(resident_bytes);
    Ok(RawUsage {
        start,
        cpu_ns,
        resident_bytes,
        peak_footprint_bytes,
        exited,
    })
}
