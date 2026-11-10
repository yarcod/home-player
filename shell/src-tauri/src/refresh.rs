//! Switching the TV's refresh rate to a film's, and back.
//!
//! Every failure here is logged and swallowed: a film must always play, and
//! at worst it plays at 60 Hz.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Instant;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use home_player_shell_core::display::{parse_outputs, pick_mode, target_hz, Output};

/// Time for the TV to lock onto a new signal before the film starts.
pub const SETTLE_MS: u64 = 2500;

/// Set while the TV is on a film's rate, so a wake from sleep does not drag it
/// back to 60 Hz under a film.
pub static FILM_RATE_ACTIVE: AtomicBool = AtomicBool::new(false);

fn enabled() -> bool {
    std::env::var("HOMEPLAYER_REFRESH_MATCH").map_or(true, |v| v != "off")
}

/// A normal modeset takes a second or two; past this the tool is hung.
pub const KSCREEN_TIMEOUT: Duration = Duration::from_secs(10);

/// One change at a time, listing through settling, so a restore never reads a
/// listing the previous change has not yet landed in.
static CHANGE: Mutex<()> = Mutex::new(());

/// What to do about a wanted mode on an output.
#[derive(Debug, PartialEq)]
pub enum Plan {
    AlreadyThere,
    Apply { output: String, mode_id: String },
}

/// Decided on size and rate, not id: the TV lists the same mode twice
/// (7 and 9 at 60 Hz) and either may be the one in use.
pub fn plan(output: &Output, width: u32, height: u32, hz: f64) -> Result<Plan, String> {
    let mode = pick_mode(&output.modes, width, height, hz)
        .ok_or_else(|| format!("no {width}x{height}@{hz} mode on {}", output.name))?;
    let current = output.current.as_ref().and_then(|id| output.modes.iter().find(|m| &m.id == id));
    if current.is_some_and(|c| c.width == mode.width && c.height == mode.height && (c.hz - mode.hz).abs() < 0.005) {
        return Ok(Plan::AlreadyThere);
    }
    Ok(Plan::Apply { output: output.name.clone(), mode_id: mode.id.clone() })
}

fn run_kscreen(args: &[String]) -> Result<String, String> {
    let mut child = Command::new("kscreen-doctor")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("kscreen-doctor: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("kscreen-doctor: no stdout")?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + KSCREEN_TIMEOUT;
    let status = loop {
        match child.try_wait().map_err(|e| format!("kscreen-doctor: {e}"))? {
            Some(status) => break status,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("kscreen-doctor timed out after {KSCREEN_TIMEOUT:?}"));
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let out = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(format!("kscreen-doctor exited {status}"));
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn try_set(width: u32, height: u32, hz: f64, settle: bool) -> Result<(), String> {
    let listing = run_kscreen(&["-o".to_string()])?;
    let output = parse_outputs(&listing).into_iter().next().ok_or("no enabled output")?;
    if let Plan::Apply { output, mode_id } = plan(&output, width, height, hz)? {
        run_kscreen(&[format!("output.{output}.mode.{mode_id}")])?;
        if settle {
            std::thread::sleep(Duration::from_millis(SETTLE_MS));
        }
    }
    Ok(())
}

fn set_locked(fps: Option<f64>, settle: bool) {
    let (hz, film) = match fps.and_then(target_hz) {
        Some(hz) => (hz, true),
        None => (60.0, false),
    };
    // Set before applying, so a wake racing the switch does not undo it...
    FILM_RATE_ACTIVE.store(film, Ordering::SeqCst);
    if let Err(e) = try_set(1920, 1080, hz, settle) {
        eprintln!("refresh: {e}");
        // ...but a switch that failed leaves nothing for the flag to protect.
        FILM_RATE_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// Match a film's frame rate (`Some`), or return to 1920x1080@60 (`None`).
pub fn set(fps: Option<f64>, settle: bool) {
    if !enabled() {
        return;
    }
    let _one_at_a_time = CHANGE.lock().unwrap_or_else(|e| e.into_inner());
    set_locked(fps, settle);
}

/// Back to 60 Hz unless a film holds the TV at its own rate.
pub fn restore_unless_film() {
    if !enabled() {
        return;
    }
    let _one_at_a_time = CHANGE.lock().unwrap_or_else(|e| e.into_inner());
    if !FILM_RATE_ACTIVE.load(Ordering::SeqCst) {
        set_locked(None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use home_player_shell_core::display::Mode;

    fn mode(id: &str, hz: f64) -> Mode {
        Mode { id: id.into(), width: 1920, height: 1080, hz }
    }

    fn out(current: &str) -> Output {
        Output {
            name: "DP-1".into(),
            modes: vec![mode("7", 60.0), mode("9", 60.0), mode("18", 24.0), mode("19", 24.0)],
            current: Some(current.into()),
        }
    }

    #[test]
    fn a_duplicate_of_the_wanted_mode_is_already_there() {
        assert_eq!(plan(&out("9"), 1920, 1080, 60.0), Ok(Plan::AlreadyThere));
        assert_eq!(plan(&out("19"), 1920, 1080, 24.0), Ok(Plan::AlreadyThere));
    }

    #[test]
    fn a_different_rate_is_applied() {
        assert_eq!(
            plan(&out("9"), 1920, 1080, 24.0),
            Ok(Plan::Apply { output: "DP-1".into(), mode_id: "18".into() })
        );
    }

    #[test]
    fn a_missing_mode_is_an_error() {
        assert!(plan(&out("9"), 1920, 1080, 48.0).is_err());
    }
}
