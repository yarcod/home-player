//! Android apps run in their own window over the kiosk, which closes when the
//! app leaves the screen. The only thing that reliably makes one leave is
//! Android's own Home, so the remote's way home has to go through it.

use std::io::Read;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use home_player_shell_core::bridge::app_ready::{parse_reply, AppEvent};

const LAUNCHER: &str = "android-launch";

static OPEN: AtomicBool = AtomicBool::new(false);
static LISTENER: OnceLock<Box<dyn Fn(AppEvent) + Send + Sync>> = OnceLock::new();

/// Whether `program` is the launcher, whose answer says when the app is up.
pub fn is_launcher(program: &str) -> bool {
    program == LAUNCHER
}

pub fn set_listener(listener: impl Fn(AppEvent) + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(listener));
}

/// Wait for the launcher's one-line answer, which comes once the app has drawn
/// (or has failed to), and pass it on.
pub fn watch(mut child: Child) {
    std::thread::spawn(move || {
        let mut out = String::new();
        if let Some(mut stdout) = child.stdout.take() {
            let _ = stdout.read_to_string(&mut out);
        }
        let code = child.wait().ok().and_then(|status| status.code());
        if let Some(listener) = LISTENER.get() {
            listener(parse_reply(&out, code));
        }
    });
}

/// Remember that an app may be in front. It may also have been closed from its
/// own title bar since, which is why this is a "may": an extra Home is harmless.
pub fn note_launch(program: &str) {
    if is_launcher(program) {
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
