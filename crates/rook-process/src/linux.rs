//! Read-only Linux process usage via `/proc/<pid>/stat` and `/proc/<pid>/status`.
use std::{
    ffi::{c_int, c_long},
    fs, io,
};

const SC_CLK_TCK: c_int = 2;

unsafe extern "C" {
    fn sysconf(name: c_int) -> c_long;
}

pub(super) struct RawUsage {
    pub start: u64,
    pub cpu_ns: u64,
    pub resident_bytes: u64,
    pub peak_footprint_bytes: u64,
    pub exited: bool,
}

pub(super) fn ticks_per_second() -> io::Result<u64> {
    // SAFETY: sysconf(_SC_CLK_TCK) is a read-only POSIX query.
    let hz = unsafe { sysconf(SC_CLK_TCK) };
    u64::try_from(hz)
        .ok()
        .filter(|&v| v > 0)
        .ok_or_else(|| io::Error::other("Linux clock tick rate unavailable"))
}

pub(super) fn read(pid: i32, hz: u64) -> io::Result<RawUsage> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let rparen = stat
        .rfind(')')
        .ok_or_else(|| io::Error::other("malformed /proc stat"))?;
    let after = stat
        .get(rparen + 2..)
        .ok_or_else(|| io::Error::other("truncated /proc stat"))?;
    let fields: Vec<&str> = after.split_whitespace().collect();
    // After ") ", fields[0] is field 3 (state):
    // fields[11] = utime (field 14), fields[12] = stime (field 15),
    // fields[19] = starttime (field 22).
    if fields.len() <= 19 {
        return Err(io::Error::other("short /proc stat"));
    }
    let state = fields[0];
    let exited = matches!(state, "Z" | "X" | "x");
    let utime: u64 = fields[11]
        .parse()
        .map_err(|_| io::Error::other("invalid /proc utime"))?;
    let stime: u64 = fields[12]
        .parse()
        .map_err(|_| io::Error::other("invalid /proc stime"))?;
    let start: u64 = fields[19]
        .parse()
        .map_err(|_| io::Error::other("invalid /proc starttime"))?;
    if start == 0 {
        return Err(io::Error::other("process usage has no birth identity"));
    }
    let ticks = u128::from(utime) + u128::from(stime);
    let cpu_ns = u64::try_from(ticks * 1_000_000_000u128 / u128::from(hz))
        .map_err(|_| io::Error::other("process CPU counter overflow"))?;

    let status = fs::read_to_string(format!("/proc/{pid}/status"))?;
    let mut resident_bytes = 0u64;
    let mut peak_footprint_bytes = 0u64;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            if let Some(kb) = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
            {
                resident_bytes = kb.saturating_mul(1024);
            }
        } else if let Some(rest) = line.strip_prefix("VmHWM:") {
            if let Some(kb) = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
            {
                peak_footprint_bytes = kb.saturating_mul(1024);
            }
        }
    }
    if peak_footprint_bytes < resident_bytes {
        peak_footprint_bytes = resident_bytes;
    }
    Ok(RawUsage {
        start,
        cpu_ns,
        resident_bytes,
        peak_footprint_bytes,
        exited,
    })
}
