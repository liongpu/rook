//! Read-only native process usage. Retain ownership of the child while sampling.
//! This crate never signals a PID or changes host limits.
use std::io;

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod linux;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos;
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod windows;

#[derive(Clone, Copy, Debug)]
pub struct Usage {
    pub start: u64,
    pub cpu_ns: u64,
    pub resident_bytes: u64,
    pub peak_footprint_bytes: u64,
    pub exited: bool,
}

#[derive(Clone, Copy)]
pub struct Sampler {
    #[cfg(target_os = "macos")]
    numerator: u32,
    #[cfg(target_os = "macos")]
    denominator: u32,
    #[cfg(target_os = "linux")]
    hz: u64,
}

impl Sampler {
    pub fn new() -> io::Result<Self> {
        #[cfg(target_os = "macos")]
        {
            let (numerator, denominator) = macos::timebase()?;
            Ok(Self {
                numerator,
                denominator,
            })
        }
        #[cfg(target_os = "linux")]
        {
            let hz = linux::ticks_per_second()?;
            Ok(Self { hz })
        }
        #[cfg(target_os = "windows")]
        {
            Ok(Self {})
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        Err(io::Error::other("native process usage backend unavailable"))
    }

    pub fn read(&self, pid: u32) -> io::Result<Usage> {
        let pid_i32 = i32::try_from(pid)
            .ok()
            .filter(|&pid| pid > 0)
            .ok_or_else(|| io::Error::other("invalid process usage PID"))?;
        #[cfg(target_os = "macos")]
        {
            let raw = macos::read(pid_i32)?;
            Ok(Usage {
                start: raw.start,
                cpu_ns: ticks_to_ns(raw.user, raw.system, self.numerator, self.denominator)?,
                resident_bytes: raw.resident_bytes,
                peak_footprint_bytes: raw.peak_footprint_bytes,
                exited: raw.exited,
            })
        }
        #[cfg(target_os = "linux")]
        {
            let raw = linux::read(pid_i32, self.hz)?;
            Ok(Usage {
                start: raw.start,
                cpu_ns: raw.cpu_ns,
                resident_bytes: raw.resident_bytes,
                peak_footprint_bytes: raw.peak_footprint_bytes,
                exited: raw.exited,
            })
        }
        #[cfg(target_os = "windows")]
        {
            let _ = pid_i32;
            let raw = windows::read(pid)?;
            Ok(Usage {
                start: raw.start,
                cpu_ns: raw.cpu_ns,
                resident_bytes: raw.resident_bytes,
                peak_footprint_bytes: raw.peak_footprint_bytes,
                exited: raw.exited,
            })
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            let _ = pid_i32;
            Err(io::Error::other("native process usage backend unavailable"))
        }
    }
}

#[cfg(any(target_os = "macos", test))]
fn ticks_to_ns(user: u64, system: u64, numerator: u32, denominator: u32) -> io::Result<u64> {
    if numerator == 0 || denominator == 0 {
        return Err(io::Error::other("invalid Mach CPU timebase"));
    }
    let ns =
        (u128::from(user) + u128::from(system)) * u128::from(numerator) / u128::from(denominator);
    u64::try_from(ns).map_err(|_| io::Error::other("process CPU counter overflow"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mach_ticks_do_not_wrap_or_divide_by_zero() {
        assert_eq!(ticks_to_ns(3, 3, 125, 3).unwrap(), 250);
        assert_eq!(ticks_to_ns(9, 2, 1, 1).unwrap(), 11);
        assert!(ticks_to_ns(u64::MAX, 1, 1, 1).is_err());
        assert!(ticks_to_ns(1, 1, 1, 0).is_err());
    }
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    #[test]
    fn actual_process_and_invalid_pid() {
        let sampler = Sampler::new().unwrap();
        assert!(sampler.read(0).is_err());
        let before = sampler.read(std::process::id()).unwrap();
        let after = sampler.read(std::process::id()).unwrap();
        assert!(before.start > 0 && !before.exited && before.resident_bytes > 0);
        assert_eq!(before.start, after.start);
        assert!(after.cpu_ns >= before.cpu_ns);
        assert!(after.peak_footprint_bytes > 0);
    }
}
