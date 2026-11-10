//! Switching the TV's refresh rate to a film's, and back.
//!
//! Every failure here is logged and swallowed: a film must always play, and
//! at worst it plays at 60 Hz.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use home_player_shell_core::display::{parse_outputs, pick_mode, target_hz};

/// Time for the TV to lock onto a new signal before the film starts.
pub const SETTLE_MS: u64 = 2500;

/// Set while the TV is on a film's rate, so a wake from sleep does not drag it
/// back to 60 Hz under a film.
pub static FILM_RATE_ACTIVE: AtomicBool = AtomicBool::new(false);

fn enabled() -> bool {
    std::env::var("HOMEPLAYER_REFRESH_MATCH").map_or(true, |v| v != "off")
}

fn try_set(width: u32, height: u32, hz: f64, settle: bool) -> Result<(), String> {
    let out = Command::new("kscreen-doctor").arg("-o").output().map_err(|e| format!("kscreen-doctor: {e}"))?;
    let listing = String::from_utf8_lossy(&out.stdout);
    let output = parse_outputs(&listing).into_iter().next().ok_or("no enabled output")?;
    let mode = pick_mode(&output.modes, width, height, hz).ok_or_else(|| format!("no {width}x{height}@{hz} mode on {}", output.name))?;
    if output.current.as_deref() == Some(mode.id.as_str()) {
        return Ok(());
    }
    let status = Command::new("kscreen-doctor")
        .arg(format!("output.{}.mode.{}", output.name, mode.id))
        .status()
        .map_err(|e| format!("kscreen-doctor: {e}"))?;
    if !status.success() {
        return Err(format!("kscreen-doctor exited {status}"));
    }
    if settle {
        std::thread::sleep(Duration::from_millis(SETTLE_MS));
    }
    Ok(())
}

/// Match a film's frame rate (`Some`), or return to 1920x1080@60 (`None`).
pub fn set(fps: Option<f64>, settle: bool) {
    if !enabled() {
        return;
    }
    let (hz, film) = match fps.and_then(target_hz) {
        Some(hz) => (hz, true),
        None => (60.0, false),
    };
    // Marked first, so a wake that races this does not undo it.
    FILM_RATE_ACTIVE.store(film, Ordering::SeqCst);
    if let Err(e) = try_set(1920, 1080, hz, settle) {
        eprintln!("refresh: {e}");
    }
}

/// Back to 60 Hz unless a film holds the TV at its own rate.
pub fn restore_unless_film() {
    if !FILM_RATE_ACTIVE.load(Ordering::SeqCst) {
        set(None, false);
    }
}
