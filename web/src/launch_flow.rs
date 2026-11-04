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
///   is up: dispatch it via the bridge exactly once (`Dispatch`).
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
pub fn classify_launch_msg(active: Option<&str>, session: &LaunchSession) -> LaunchMsgAction {
    match active {
        Some(id) if id == session.item_id => {
            if session.phase == "ready" && session.action.is_some() {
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
