//! Android apps run in their own window over the kiosk, which closes when the
//! app leaves the screen. The only thing that reliably makes one leave is
//! Android's own Home, so the remote's way home has to go through it.

use std::io::Read;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;

use home_player_shell_core::bridge::app_ready::{parse_reply, AppEvent};

const LAUNCHER: &str = "android-launch";

static OPEN: AtomicBool = AtomicBool::new(false);
static LISTENER: OnceLock<Box<dyn Fn(AppEvent, &str) + Send + Sync>> = OnceLock::new();
/// The newest launch. The launcher can take half a minute to answer; only the
/// newest one's answer is passed on, as with streams (`stream::CURRENT`).
static LATEST: AtomicU64 = AtomicU64::new(0);

/// Whether `program` is the launcher, whose answer says when the app is up.
pub fn is_launcher(program: &str) -> bool {
    program == LAUNCHER
}

pub fn set_listener(listener: impl Fn(AppEvent, &str) + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(listener));
}

fn begin_launch() -> u64 {
    LATEST.fetch_add(1, Ordering::SeqCst) + 1
}

fn is_latest(id: u64) -> bool {
    LATEST.load(Ordering::SeqCst) == id
}

/// Wait for the launcher's one-line answer, which comes once the app has drawn
/// (or has failed to), and pass it on with `launch`, the value it was started
/// with. A launch made since makes it stale: it is dropped, or an app backed
/// out of could be taken for the next one.
pub fn watch(mut child: Child, launch: String) {
    let id = begin_launch();
    std::thread::spawn(move || {
        let mut out = String::new();
        if let Some(mut stdout) = child.stdout.take() {
            let _ = stdout.read_to_string(&mut out);
        }
        let code = child.wait().ok().and_then(|status| status.code());
        if !is_latest(id) {
            return;
        }
        if let Some(listener) = LISTENER.get() {
            listener(parse_reply(&out, code), &launch);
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

/// Type `text` into the focused Android app. The launcher takes it as one
/// argument, so spaces and Swedish letters need no quoting, and no shell is
/// involved. Nothing is typed for empty text.
pub fn type_text(text: &str) {
    if text.is_empty() {
        return;
    }
    if let Err(e) = Command::new(LAUNCHER).arg("--type").arg(text).spawn() {
        eprintln!("{LAUNCHER} --type: {e}");
    }
}

/// Whether a voice capture for an Android app is running.
static CAPTURING: AtomicBool = AtomicBool::new(false);

/// Claim the capture; false if one is already running.
pub fn begin_capture() -> bool {
    !CAPTURING.swap(true, Ordering::SeqCst)
}

pub fn end_capture() {
    CAPTURING.store(false, Ordering::SeqCst);
}

pub fn capturing() -> bool {
    CAPTURING.load(Ordering::SeqCst)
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
    fn only_the_newest_launch_answers() {
        // A, then B before A's launcher has answered: A's answer is stale.
        let a = begin_launch();
        let b = begin_launch();
        assert!(!is_latest(a));
        assert!(is_latest(b));
    }

    #[test]
    fn one_capture_at_a_time() {
        end_capture();
        assert!(begin_capture());
        assert!(capturing());
        assert!(!begin_capture());
        end_capture();
        assert!(!capturing());
        assert!(begin_capture());
        end_capture();
    }

    #[test]
    fn only_android_launches_count() {
        note_launch("moonlight");
        assert!(!is_open());
        note_launch(LAUNCHER);
        assert!(is_open());
        OPEN.store(false, Ordering::SeqCst);
    }
}
