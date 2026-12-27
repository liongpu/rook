//! Compile-time-only diagnostics. No page/runtime switch and no authority change.
//! Instrumented timings locate phases, not benchmark performance.
#[cfg(feature = "startup-profile")]
static SILENT_PROBE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Called before creating any threads in a dedicated allocation probe process.
/// Only profile records are suppressed. Other stderr output remains an error.
#[cfg(feature = "startup-profile")]
pub fn silence_probe() {
    SILENT_PROBE.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "startup-profile")]
pub(crate) fn silent_probe() -> bool {
    SILENT_PROBE.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(feature = "startup-profile")]
mod enabled {
    use std::{
        io::Write,
        sync::{
            OnceLock,
            atomic::{AtomicUsize, Ordering},
        },
        time::{Instant, SystemTime, UNIX_EPOCH},
    };
    static START: OnceLock<Instant> = OnceLock::new();
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    pub fn mark(label: &'static str) {
        if super::silent_probe() {
            return;
        }
        let now = Instant::now();
        let start = START.get_or_init(|| now);
        let index = COUNT.fetch_add(1, Ordering::Relaxed);
        if index >= 24 {
            return;
        }
        let Ok(wall) = SystemTime::now().duration_since(UNIX_EPOCH) else {
            return;
        };
        let row = serde_json::json!({"marker":"__rook_startup_profile_v1__", "pid":std::process::id(),"index":index,"label":label,"elapsed_us":now.duration_since(*start).as_micros(),"unix_ns":wall.as_nanos()});
        if let Ok(mut bytes) = serde_json::to_vec(&row) {
            bytes.push(b'\n');
            let _ = std::io::stderr().lock().write_all(&bytes);
        }
    }
    pub fn forward(bytes: &[u8]) {
        let _ = std::io::stderr().lock().write_all(bytes);
    }
}
#[inline(always)]
pub fn mark(label: &'static str) {
    #[cfg(feature = "startup-profile")]
    enabled::mark(label);
    #[cfg(not(feature = "startup-profile"))]
    let _ = label;
}
#[inline(always)]
pub fn forward(bytes: &[u8]) {
    #[cfg(feature = "startup-profile")]
    enabled::forward(bytes);
    #[cfg(not(feature = "startup-profile"))]
    let _ = bytes;
}
