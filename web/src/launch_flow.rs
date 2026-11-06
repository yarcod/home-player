use crate::model::LaunchSession;
use crate::nav::Direction;
use std::cell::RefCell;

/// What's being launched, for the loading screen. Kept apart from `LaunchSession`
/// because that is replaced wholesale by every message from the backend, which
/// knows the session's progress but has no reason to know its artwork.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LaunchTarget {
    pub item_id: String,
    pub title: String,
    pub backdrop: Option<String>,
    pub logo: Option<String>,
    /// A store client rather than a game: `store:steam`.
    pub store: Option<String>,
}

thread_local! {
    static TARGET: RefCell<Option<LaunchTarget>> = const { RefCell::new(None) };
}

pub fn set_launch_target(target: LaunchTarget) {
    TARGET.with(|t| *t.borrow_mut() = Some(target));
}

pub fn launch_target() -> Option<LaunchTarget> {
    TARGET.with(|t| t.borrow().clone())
}

/// How blurred the game's art is at each step: it sharpens as the launch nears the
/// game. Prompts and failures keep it soft, as the text over it is what matters.
pub fn blur_for_phase(phase: &str) -> u32 {
    match phase {
        "allocating" => 28,
        "reconfiguring_gpu" => 22,
        "waking_vm" => 14,
        "starting_stream" => 6,
        "connecting" => 0,
        _ => 18,
    }
}

/// Whether a launch is past the backend and waiting on Moonlight.
pub fn is_connecting(session: Option<&LaunchSession>) -> bool {
    session.map(|s| s.phase == "connecting").unwrap_or(false)
}

/// What the caller should do with an incoming `launch_session` WS message,
/// given which item (if any) is the currently active launch.
///
/// Spec (GPU orchestration launch wiring, defect fixes):
/// - A message for any item other than the active one is a stale/redelivered
///   message from a previous launch and must be dropped entirely (`Ignore`).
/// - A `ready` message carrying an action for the active item means the VM
///   is up: dispatch it via the bridge exactly once (`Dispatch`), but only once
///   Play has been pressed. A game's page claims as it opens, so the PC can be
///   ready well before anyone asks to play; until then it's only shown (`Show`).
/// - A `failed` message for the active item is terminal: show it to the user,
///   but the caller must also clear the active item afterwards so that any
///   later stray message for it is ignored (`ShowTerminal`).
/// - Anything else for the active item (progress steps, `pending_confirmation`,
///   or `ready` without an action) is shown as-is (`Show`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchMsgAction {
    Ignore,
    Show,
    ShowTerminal,
    Dispatch,
}

/// Pure classifier for `on_launch` WS messages. See `LaunchMsgAction` for the
/// full behavior contract.
pub fn classify_launch_msg(active: Option<&str>, session: &LaunchSession, play_pressed: bool) -> LaunchMsgAction {
    match active {
        Some(id) if id == session.item_id => {
            if session.phase == "ready" && session.action.is_some() && play_pressed {
                LaunchMsgAction::Dispatch
            } else if session.phase == "failed" {
                LaunchMsgAction::ShowTerminal
            } else {
                LaunchMsgAction::Show
            }
        }
        _ => LaunchMsgAction::Ignore,
    }
}

/// How long waking the gaming PC typically takes, in seconds. Only waking gets a
/// countdown: it's the one stage with a known length.
pub const WAKING_S: f64 = 90.0;

/// Said on a game's page when the GPU kept from the last game is the wrong size.
pub const PROFILE_MISMATCH_TEXT: &str =
    "This game needs a bigger share of the graphics card. The PC restarts, about 90 s.";

thread_local! {
    /// The item whose launch is waking the PC, and when its first `waking_vm` came.
    static WAKING: RefCell<Option<(String, f64)>> = const { RefCell::new(None) };
}

/// Note a launch message: the first `waking_vm` for an item starts its countdown.
pub fn note_waking(session: &LaunchSession, now_s: f64) {
    if session.phase != "waking_vm" {
        return;
    }
    WAKING.with(|w| {
        let mut w = w.borrow_mut();
        if w.as_ref().map(|(id, _)| id != &session.item_id).unwrap_or(true) {
            *w = Some((session.item_id.clone(), now_s));
        }
    });
}

/// A new launch starts its own countdown.
pub fn clear_waking() {
    WAKING.with(|w| *w.borrow_mut() = None);
}

/// When `item_id`'s launch started waking the PC, in epoch seconds.
pub fn waking_since(item_id: &str) -> Option<f64> {
    WAKING.with(|w| w.borrow().as_ref().filter(|(id, _)| id == item_id).map(|(_, at)| *at))
}

/// Seconds of waking left, counted from the first `waking_vm`; never below nothing.
pub fn waking_left(now_s: f64, waking_since_s: Option<f64>) -> u64 {
    let since = waking_since_s.unwrap_or(now_s);
    (WAKING_S - (now_s - since)).max(0.0).ceil() as u64
}

/// The quiet line on a game's page saying how the gaming PC is getting on.
/// None when there's nothing to say, or a prompt says it instead.
pub fn pc_status_line(session: Option<&LaunchSession>, now_s: f64, waking_since_s: Option<f64>) -> Option<String> {
    let session = session?;
    Some(match session.phase.as_str() {
        "waking_vm" => format!("Getting the gaming PC ready · about {} s", waking_left(now_s, waking_since_s)),
        "ready" => "Gaming PC ready".to_string(),
        "reconfiguring_gpu" => "Resizing the graphics card’s share. This takes a few minutes.".to_string(),
        "allocating" | "starting_stream" => "Getting the gaming PC ready".to_string(),
        "failed" => format!("Launch failed: {}", session.reason.clone().unwrap_or_default()),
        _ => return None,
    })
}

/// Whether the GPU kept warm from the last game is the wrong size for this one,
/// so getting it ready means a resize and a restart.
pub fn profile_mismatch(item_profile: &str, warm: Option<&str>) -> bool {
    warm.map(|w| w != item_profile).unwrap_or(false)
}

/// What Back on a game's page does with its launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageBack {
    /// Nothing was started: just close.
    Close,
    /// Nothing has been granted yet (a prompt is up), or it failed: cancel as
    /// the launch screen does.
    Cancel,
    /// Keep the claim and the waking PC for the next game.
    Leave,
}

pub fn page_back(session: Option<&LaunchSession>) -> PageBack {
    match session.map(|s| s.phase.as_str()) {
        None => PageBack::Close,
        Some("pending_confirmation" | "app_running" | "failed") => PageBack::Cancel,
        Some(_) => PageBack::Leave,
    }
}

/// What a directional input should do while the launch overlay is showing
/// (i.e. `launch` is `Some`). The overlay owns input exclusively while
/// visible — see `App`'s input closure, which checks this before any of the
/// normal focus/select handling runs.
///
/// Spec (final-review fix: the overlay was mouse-only, stranding remote/gamepad
/// users — unreachable confirm/cancel buttons, focus moving under the opaque
/// overlay, Enter re-triggering Select on a hidden card):
/// - `Select` while `pending_confirmation` mirrors the overlay's "Suspend it"
///   button (`Confirm`) unless focus is on another of its buttons, which the
///   input handler checks first.
/// - `Back` always cancels, regardless of phase (`Cancel`) — this is also the
///   only escape hatch if the WS drops mid-launch and no terminal message ever
///   arrives. `Home` cancels too, as leaving for the homescreen abandons the
///   launch; the input handler then carries on home.
/// - Everything else (including `Select` on any other phase) is swallowed so
///   focus can't move under the overlay and hidden cards can't be launched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchInputAction {
    Confirm,
    Cancel,
    Swallow,
}

/// Pure classifier for input while the launch overlay is active. See
/// `LaunchInputAction` for the full behavior contract.
pub fn launch_input_action(phase: &str, dir: Direction) -> LaunchInputAction {
    match dir {
        Direction::Back | Direction::Home => LaunchInputAction::Cancel,
        Direction::Select if phase == "pending_confirmation" => LaunchInputAction::Confirm,
        _ => LaunchInputAction::Swallow,
    }
}
