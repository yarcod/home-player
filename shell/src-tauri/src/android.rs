//! Android apps run in their own window over the kiosk, which closes when the
//! app leaves the screen. The only thing that reliably makes one leave is
//! Android's own Home, so the remote's way home has to go through it.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

const LAUNCHER: &str = "android-launch";

static OPEN: AtomicBool = AtomicBool::new(false);

/// Remember that an app may be in front. It may also have been closed from its
/// own title bar since, which is why this is a "may": an extra Home is harmless.
pub fn note_launch(program: &str) {
    if program == LAUNCHER {
        OPEN.store(true, Ordering::SeqCst);
    }
}

pub fn is_open() -> bool {
    OPEN.load(Ordering::SeqCst)
}

/// Send an open app home, if there is one.
pub fn leave() {
    if OPEN.swap(false, Ordering::SeqCst) {
        if let Err(e) = Command::new(LAUNCHER).arg("--home").spawn() {
            eprintln!("{LAUNCHER} --home: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_android_launches_count() {
        note_launch("moonlight");
        assert!(!is_open());
        note_launch(LAUNCHER);
        assert!(is_open());
        OPEN.store(false, Ordering::SeqCst);
    }
}
