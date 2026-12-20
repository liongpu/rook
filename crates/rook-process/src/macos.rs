//! Sole OS FFI scope: public SDK rusage_info_v4 and mach_timebase_info ABIs.
use std::{ffi::c_int, io};

#[repr(C)]
struct NativeUsage {
    uuid: [u8; 16],
    counters: [u64; 35],
}

#[repr(C)]
#[derive(Default)]
struct Timebase {
    numerator: u32,
    denominator: u32,
}

const _: () = assert!(std::mem::size_of::<NativeUsage>() == 296);
const _: () = assert!(std::mem::size_of::<Timebase>() == 8);

#[link(name = "proc")]
unsafe extern "C" {
    fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut *mut std::ffi::c_void) -> c_int;
}
#[link(name = "System")]
unsafe extern "C" {
    fn mach_timebase_info(info: *mut Timebase) -> c_int;
}

pub(super) struct RawUsage {
    pub start: u64,
    pub user: u64,
    pub system: u64,
    pub resident_bytes: u64,
    pub peak_footprint_bytes: u64,
    pub exited: bool,
}

pub(super) fn timebase() -> io::Result<(u32, u32)> {
    let mut info = Timebase::default();
    // SAFETY: a live aligned, writable SDK-shaped output buffer of exactly8B.
    if unsafe { mach_timebase_info(&mut info) } != 0 || info.numerator == 0 || info.denominator == 0
    {
        return Err(io::Error::other("native CPU timebase unavailable"));
    }
    Ok((info.numerator, info.denominator))
}

pub(super) fn read(pid: i32) -> io::Result<RawUsage> {
    let mut info = NativeUsage {
        uuid: [0; 16],
        counters: [0; 35],
    };
    // SAFETY: flavor4 writes exactly the SDK's296-byte rusage_info_v4. The
    // zero-initialized buffer is live/aligned through the synchronous call.
    if unsafe { proc_pid_rusage(pid, 4, (&mut info as *mut NativeUsage).cast()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if info.counters[8] == 0 {
        return Err(io::Error::other("process usage has no birth identity"));
    }
    Ok(RawUsage {
        start: info.counters[8],
        user: info.counters[0],
        system: info.counters[1],
        resident_bytes: info.counters[6],
        peak_footprint_bytes: info.counters[28],
        exited: info.counters[9] != 0,
    })
}
