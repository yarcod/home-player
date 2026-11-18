//! What a remote key does while a film is playing.
//!
//! The film itself takes the arrows: Left and Right seek, Select pauses. Up or
//! Down puts focus on the glass capsule's buttons, where the arrows walk them
//! and Down leaves again. The open "Ljud & text" panel takes every key: Up and
//! Down walk a column, Left and Right switch between the audio and subtitle
//! columns. ≡ opens the panel from anywhere.

use crate::nav::Direction;

/// How far one Left or Right press moves the film. A held key repeats.
pub const SEEK_STEP_S: f64 = 10.0;

/// The capsule's buttons, for `dom_nav`.
pub const CONTROLS_SCOPE: &str = ".player-capsule";
/// The open audio & subtitles panel, for `dom_nav`.
pub const PANEL_SCOPE: &str = ".track-panel";
/// The panel's audio column, for `dom_nav`.
pub const AUDIO_COLUMN: &str = ".track-panel .track-col-audio";
/// The panel's subtitles column, for `dom_nav`.
pub const SUBS_COLUMN: &str = ".track-panel .track-col-subs";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerKey {
    Seek(f64),
    TogglePause,
    EnterControls,
    StepControls(Direction),
    ActivateControl,
    LeaveControls,
    OpenPanel,
    StepMenu(Direction),
    SwitchColumn(Direction),
    ActivateMenu,
    CloseMenu,
    Close,
    Nothing,
}

/// `menu_open`: the track panel is up. `on_controls`: focus is on one
/// of the capsule's buttons.
pub fn player_key(dir: Direction, menu_open: bool, on_controls: bool) -> PlayerKey {
    use Direction::*;
    if menu_open {
        return match dir {
            Up | Down => PlayerKey::StepMenu(dir),
            Left | Right => PlayerKey::SwitchColumn(dir),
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
            Menu => PlayerKey::OpenPanel,
            _ => PlayerKey::Nothing,
        };
    }
    match dir {
        Left => PlayerKey::Seek(-SEEK_STEP_S),
        Right => PlayerKey::Seek(SEEK_STEP_S),
        Select => PlayerKey::TogglePause,
        Up | Down | Info => PlayerKey::EnterControls,
        Menu => PlayerKey::OpenPanel,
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

/// How far ahead of the playhead loaded data may start and still count as the
/// film's start: Jellyfin cuts copied video at keyframes, a second or two apart.
pub const MAX_START_GAP_S: f64 = 2.0;

/// Where to move a playhead that sits just before the loaded data, as a resume
/// point does when it falls before the first keyframe Jellyfin cut at. A paused
/// video never crosses that gap (hls.js only skips gaps while playing), so a
/// held film would wait under the black for a readiness that never comes.
/// None when the playhead is already on data, or nothing loaded is close ahead.
pub fn start_gap_skip(at: f64, ranges: &[(f64, f64)]) -> Option<f64> {
    if ranges.iter().any(|&(start, end)| start <= at && at <= end) {
        return None;
    }
    ranges
        .iter()
        .map(|&(start, _)| start)
        .filter(|&start| start > at && start - at <= MAX_START_GAP_S)
        .min_by(|a, b| a.total_cmp(b))
}
