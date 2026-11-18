//! What a remote key does while a film is playing.
//!
//! The key's meaning follows what is on screen (`ChromeLayer`), and Back always
//! peels off exactly one visible layer: the panel, then the bar, then the film.
//! On a clean screen Left and Right seek with a slim strip, OK pauses and puts
//! focus on play/pause, Up or Down bring the bar up. On the bar's buttons the
//! arrows walk them and Down reaches the progress bar, where Left and Right seek.
//! The open "Ljud & text" panel takes every key. ≡ opens the panel from
//! anywhere and closes it from inside.

use crate::nav::Direction;

/// How far one Left or Right press moves the film. A held key repeats.
pub const SEEK_STEP_S: f64 = 10.0;

/// The capsule's buttons, for `dom_nav`.
pub const CONTROLS_SCOPE: &str = ".player-capsule";
/// The capsule's progress bar: focusable, but not one of the buttons `dom_nav` walks.
pub const BAR_SELECTOR: &str = ".player-capsule .capsule-bar";
/// The open audio & subtitles panel, for `dom_nav`.
pub const PANEL_SCOPE: &str = ".track-panel";
/// The panel's audio column, for `dom_nav`.
pub const AUDIO_COLUMN: &str = ".track-panel .track-col-audio";
/// The panel's subtitles column, for `dom_nav`.
pub const SUBS_COLUMN: &str = ".track-panel .track-col-subs";

/// What is on screen when a key arrives, from the outermost layer in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChromeLayer {
    /// Nothing over the film.
    Hidden,
    /// Only the slim seek strip, after a seek from a clean screen.
    Strip,
    /// The bar is up with no focus in it (paused, hovered, loading).
    Shown,
    /// Focus on one of the bar's buttons.
    Buttons,
    /// Focus on the progress bar.
    Bar,
    /// The "Ljud & text" panel is open.
    Panel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerKey {
    /// Seek, with the bar as it is.
    Seek(f64),
    /// Seek and show (or extend) the slim strip.
    SeekStrip(f64),
    TogglePause,
    /// Play/pause, and put focus on play/pause.
    ToggleAndEnter,
    /// Put focus on play/pause.
    EnterControls,
    StepControls(Direction),
    ActivateControl,
    EnterBar,
    /// Hide the bar or strip, focus and all.
    HideChrome,
    OpenPanel,
    StepMenu(Direction),
    SwitchColumn(Direction),
    ActivateMenu,
    CloseMenu,
    Close,
    Nothing,
}

pub fn player_key(dir: Direction, layer: ChromeLayer) -> PlayerKey {
    use ChromeLayer::*;
    use Direction::*;
    match layer {
        Panel => match dir {
            Up | Down => PlayerKey::StepMenu(dir),
            Left | Right => PlayerKey::SwitchColumn(dir),
            Select => PlayerKey::ActivateMenu,
            Back | Menu => PlayerKey::CloseMenu,
            _ => PlayerKey::Nothing,
        },
        Bar => match dir {
            Left => PlayerKey::Seek(-SEEK_STEP_S),
            Right => PlayerKey::Seek(SEEK_STEP_S),
            Select => PlayerKey::TogglePause,
            Up => PlayerKey::EnterControls,
            Menu => PlayerKey::OpenPanel,
            Back => PlayerKey::HideChrome,
            _ => PlayerKey::Nothing,
        },
        Buttons => match dir {
            Left | Right => PlayerKey::StepControls(dir),
            Select => PlayerKey::ActivateControl,
            Down => PlayerKey::EnterBar,
            Menu => PlayerKey::OpenPanel,
            Back => PlayerKey::HideChrome,
            _ => PlayerKey::Nothing,
        },
        Hidden | Strip | Shown => match dir {
            Left | Right => {
                let by = if dir == Left { -SEEK_STEP_S } else { SEEK_STEP_S };
                if layer == Shown {
                    PlayerKey::Seek(by)
                } else {
                    PlayerKey::SeekStrip(by)
                }
            }
            Select => PlayerKey::ToggleAndEnter,
            Up | Down | Info => PlayerKey::EnterControls,
            Menu => PlayerKey::OpenPanel,
            Back if layer == Hidden => PlayerKey::Close,
            Back => PlayerKey::HideChrome,
            _ => PlayerKey::Nothing,
        },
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
