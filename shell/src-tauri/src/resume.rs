//! Notice the box waking from suspend.
//!
//! The monotonic clock stands still while the box sleeps and the boot clock
//! (`/proc/uptime`) does not, so the gap between them grows by however long it
//! slept. Watching that gap needs no D-Bus and no system hook.

use std::sync::Mutex;
use std::time::{Duration, Instant};

static LAST_RESUME: Mutex<Option<Instant>> = Mutex::new(None);

/// A gap growing by more than this between two looks means the box slept.
/// Comfortably above scheduling jitter, comfortably below any real sleep.
const SLEPT_SECONDS: f64 = 3.0;
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Whether the clocks drifted apart enough between two looks to mean a sleep.
pub fn slept(previous_gap: f64, gap: f64) -> bool {
    gap - previous_gap > SLEPT_SECONDS
}

fn boot_seconds() -> Option<f64> {
    std::fs::read_to_string("/proc/uptime").ok()?.split_whitespace().next()?.parse().ok()
}

/// Whether the box woke within `window`. The key that woke it can arrive
/// once it is up, and the power key must not then open the power menu.
pub fn resumed_within(window: Duration) -> bool {
    LAST_RESUME.lock().unwrap().is_some_and(|at| at.elapsed() < window)
}

/// Call `on_resume` each time the box wakes.
pub fn watch(on_resume: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let (Some(boot0), start) = (boot_seconds(), Instant::now()) else { return };
        let gap = |boot: f64| (boot - boot0) - start.elapsed().as_secs_f64();
        let mut previous = 0.0;
        loop {
            std::thread::sleep(LOOK_EVERY);
            let Some(boot) = boot_seconds() else { continue };
            let now = gap(boot);
            if slept(previous, now) {
                *LAST_RESUME.lock().unwrap() = Some(Instant::now());
                on_resume();
            }
            previous = now;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_is_not_sleep() {
        assert!(!slept(0.0, 0.01));
        assert!(!slept(10.0, 10.5));
    }

    #[test]
    fn a_real_gap_is_sleep() {
        assert!(slept(0.0, 3600.0));
        assert!(slept(12.0, 20.0));
    }

    #[test]
    fn no_resume_yet() {
        assert!(!resumed_within(Duration::from_secs(5)));
    }
}
