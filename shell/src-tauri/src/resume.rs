//! Notice the box waking from suspend.
//!
//! The monotonic clock stands still while the box sleeps and the boot clock
//! (`/proc/uptime`) does not, so the gap between them grows by however long it
//! slept. Watching that gap needs no D-Bus and no system hook.
//!
//! What woke it is not known here: a remote key, Wake-on-LAN and the night
//! timer look the same. The TV is left to `home_player_shell_core::tv`, which
//! waits for a person to press something.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static LAST_RESUME: Mutex<Option<Instant>> = Mutex::new(None);
static CLOCKS: Mutex<Option<Clocks>> = Mutex::new(None);
static ON_RESUME: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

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

struct Clocks {
    boot0: f64,
    start: Instant,
    previous: f64,
}

/// Whether the box woke within `window`. The key that woke it can arrive
/// once it is up, and the power key must not then open the power menu.
pub fn resumed_within(window: Duration) -> bool {
    LAST_RESUME.lock().unwrap().is_some_and(|at| at.elapsed() < window)
}

/// Look now whether the box slept since the last look, and if so run the
/// resume handler before returning. The watcher looks every second; a key
/// arriving from the remote looks too, so the key that woke the box is not
/// handled as if the box had never slept.
pub fn notice() {
    let woke = {
        let mut clocks = CLOCKS.lock().unwrap();
        let Some(c) = clocks.as_mut() else { return };
        let Some(boot) = boot_seconds() else { return };
        let gap = (boot - c.boot0) - c.start.elapsed().as_secs_f64();
        let woke = slept(c.previous, gap);
        c.previous = gap;
        if woke {
            *LAST_RESUME.lock().unwrap() = Some(Instant::now());
        }
        woke
    };
    if woke {
        if let Some(on_resume) = ON_RESUME.get() {
            on_resume();
        }
    }
}

/// Call `on_resume` each time the box wakes.
pub fn watch(on_resume: impl Fn() + Send + Sync + 'static) {
    let Some(boot0) = boot_seconds() else { return };
    if ON_RESUME.set(Box::new(on_resume)).is_err() {
        return;
    }
    *CLOCKS.lock().unwrap() = Some(Clocks { boot0, start: Instant::now(), previous: 0.0 });
    std::thread::spawn(|| loop {
        std::thread::sleep(LOOK_EVERY);
        notice();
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
