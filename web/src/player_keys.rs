//! What a remote key does while a film is playing.
//!
//! The film itself takes the arrows: Left and Right seek, Select pauses. Up or
//! Down puts focus on the player's own buttons (Audio, Subtitles, Close), where
//! the arrows walk them and Down leaves again. An open track menu takes every
//! key. ≡ goes straight to the subtitles.

use crate::nav::Direction;

/// How far one Left or Right press moves the film. A held key repeats.
pub const SEEK_STEP_S: f64 = 10.0;

/// The player's buttons, for `dom_nav`.
pub const CONTROLS_SCOPE: &str = ".player-controls-top";
/// An open subtitle or audio menu, for `dom_nav`.
pub const MENU_SCOPE: &str = ".player-scrim .overlay-scrim";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerKey {
    Seek(f64),
    TogglePause,
    EnterControls,
    StepControls(Direction),
    ActivateControl,
    LeaveControls,
    OpenSubtitles,
    StepMenu(Direction),
    ActivateMenu,
    CloseMenu,
    Close,
    Nothing,
}

/// `menu_open`: a subtitle or audio menu is up. `on_controls`: focus is on one
/// of the player's buttons.
pub fn player_key(dir: Direction, menu_open: bool, on_controls: bool) -> PlayerKey {
    use Direction::*;
    if menu_open {
        return match dir {
            Up | Down | Left | Right => PlayerKey::StepMenu(dir),
            Select => PlayerKey::ActivateMenu,
            Back | Menu => PlayerKey::CloseMenu,
            _ => PlayerKey::Nothing,
        };
    }
    if on_controls {
        return match dir {
            Left | Right => PlayerKey::StepControls(dir),
            Select => PlayerKey::ActivateControl,
            Down | Back => PlayerKey::LeaveControls,
            Menu => PlayerKey::OpenSubtitles,
            _ => PlayerKey::Nothing,
        };
    }
    match dir {
        Left => PlayerKey::Seek(-SEEK_STEP_S),
        Right => PlayerKey::Seek(SEEK_STEP_S),
        Select => PlayerKey::TogglePause,
        Up | Down | Info => PlayerKey::EnterControls,
        Menu => PlayerKey::OpenSubtitles,
        Back => PlayerKey::Close,
        _ => PlayerKey::Nothing,
    }
}

/// Where a seek of `by` seconds from `at` lands: never before the start, and
/// short of the end so a press near it doesn't finish the film. A stream whose
/// length isn't known yet is not held at an end.
pub fn seek_target(at: f64, by: f64, duration: f64) -> f64 {
    let to = (at + by).max(0.0);
    if duration.is_finite() && duration > 1.0 {
        to.min(duration - 1.0)
    } else {
        to
    }
}
