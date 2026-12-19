//! Step timings inside one command, reported with the read's own `timing_ms`.
//!
//! The room lookup runs deep inside the platform code; it records its steps here and
//! the read merges them into its timing map, so a slow step shows by name.
use std::sync::Mutex;
use std::time::Instant;

static LAPS: Mutex<Vec<(&'static str, u128)>> = Mutex::new(Vec::new());

/// Record the time since `since` under `name`; a repeated name adds up.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn lap(name: &'static str, since: Instant) {
    if let Ok(mut laps) = LAPS.lock() {
        let ms = since.elapsed().as_millis();
        match laps.iter_mut().find(|(n, _)| *n == name) {
            Some((_, total)) => *total += ms,
            None => laps.push((name, ms)),
        }
    }
}

/// The steps recorded since the last call.
pub fn take() -> Vec<(&'static str, u128)> {
    LAPS.lock().map(|mut laps| std::mem::take(&mut *laps)).unwrap_or_default()
}
