use crate::i18n::t;
use crate::model::LaunchSession;
use crate::nav::Direction;
use futures::future::{FutureExt, LocalBoxFuture, Shared};
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use wasm_bindgen_futures::spawn_local;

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
        "ready" => 3,
        "connecting" | "starting_game" => 0,
        _ => 18,
    }
}

/// Where a step of the launch screen's track is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Pending,
    Active,
    Done,
}

impl StepState {
    pub fn as_str(self) -> &'static str {
        match self {
            StepState::Pending => "pending",
            StepState::Active => "active",
            StepState::Done => "done",
        }
    }
}

/// The track's steps, as things you can picture: the graphics card, the
/// gaming PC, the stream between it and the TV, and the game itself.
pub const STEPS: [&str; 4] = ["gpu", "pc", "stream", "game"];

/// What a step is called.
pub fn step_label(step: &str) -> String {
    match step {
        "gpu" => t::games_step_gpu(),
        "pc" => t::games_step_pc(),
        "stream" => t::games_step_stream(),
        _ => t::games_step_game(),
    }
}

/// Which step a phase is on, if it is one of the track's.
fn step_for_phase(phase: &str) -> Option<usize> {
    Some(match phase {
        "allocating" | "reconfiguring_gpu" => 0,
        "waking_vm" | "starting_stream" => 1,
        // The PC is up and the stream is next.
        "ready" | "connecting" => 2,
        "starting_game" => 3,
        _ => return None,
    })
}

/// Each step's state for `phase`: those before it done, its own active. A
/// phase skipped (the PC already awake) is simply done. None for prompts and
/// failures, which have no track.
pub fn step_states(phase: &str) -> Option<[StepState; 4]> {
    let at = step_for_phase(phase)?;
    Some(std::array::from_fn(|i| match i.cmp(&at) {
        std::cmp::Ordering::Less => StepState::Done,
        std::cmp::Ordering::Equal => StepState::Active,
        std::cmp::Ordering::Greater => StepState::Pending,
    }))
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
pub fn profile_mismatch_text() -> String {
    t::games_profile_mismatch()
}

thread_local! {
    /// When the gaming PC started waking, from the first `waking_vm`. It's the
    /// PC that wakes, not the game: a claim for another game while it wakes
    /// keeps counting from the same moment.
    static WAKING: RefCell<Option<f64>> = const { RefCell::new(None) };
}

/// Note a launch message. The first `waking_vm` starts the countdown; the PC
/// being up (`ready`), giving up (`failed`) or going off to be resized
/// (`reconfiguring_gpu`) ends it, so the next wake counts afresh.
pub fn note_waking(session: &LaunchSession, now_s: f64) {
    WAKING.with(|w| {
        let mut w = w.borrow_mut();
        match session.phase.as_str() {
            "waking_vm" => {
                if w.is_none() {
                    *w = Some(now_s);
                }
            }
            "ready" | "failed" | "reconfiguring_gpu" => *w = None,
            _ => {}
        }
    });
}

/// The PC is no longer being woken for anyone (a launch was cancelled).
pub fn clear_waking() {
    WAKING.with(|w| *w.borrow_mut() = None);
}

/// When the gaming PC started waking, in epoch seconds.
pub fn waking_since() -> Option<f64> {
    WAKING.with(|w| *w.borrow())
}

type Claim = Shared<LocalBoxFuture<'static, ()>>;

thread_local! {
    /// Each item's latest claim request, until the backend has answered it.
    static CLAIMS: RefCell<HashMap<String, Claim>> = RefCell::new(HashMap::new());
}

/// Run `request` (the claim for `item_id`) so that `claim_settled` can wait for it.
pub fn track_claim(item_id: &str, request: impl Future<Output = ()> + 'static) {
    let claim = request.boxed_local().shared();
    CLAIMS.with(|c| c.borrow_mut().insert(item_id.to_string(), claim.clone()));
    let item_id = item_id.to_string();
    let mine = claim.clone();
    spawn_local(async move {
        claim.await;
        // Only forget our own entry; a newer claim may have replaced it.
        CLAIMS.with(|c| {
            let mut c = c.borrow_mut();
            if c.get(&item_id).map(|k| k.ptr_eq(&mine)) == Some(true) {
                c.remove(&item_id);
            }
        });
    });
}

/// Once `item_id`'s claim request has been answered, so a leave or cancel sent
/// after it can't overtake it and leave a claim nothing will ever release.
pub async fn claim_settled(item_id: &str) {
    let claim = CLAIMS.with(|c| c.borrow().get(item_id).cloned());
    if let Some(claim) = claim {
        claim.await;
    }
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
        "waking_vm" => t::games_status_waking(waking_left(now_s, waking_since_s) as i64),
        "ready" => t::games_status_ready(),
        "reconfiguring_gpu" => t::games_resizing(),
        "allocating" | "starting_stream" => t::games_status_preparing(),
        "failed" => t::games_launch_failed(session.reason.clone().unwrap_or_default()),
        _ => return None,
    })
}

/// Whether the GPU kept warm from the last game is the wrong size for this one,
/// so getting it ready means a resize and a restart.
pub fn profile_mismatch(item_profile: &str, warm: Option<&str>) -> bool {
    warm.map(|w| w != item_profile).unwrap_or(false)
}

/// What's kept of a game launch backed out of once its stream was dispatched:
/// the PC is up and the claim is kept, so it reads as ready, quietly, and later
/// messages for it (the leave's `release_at`) update it and bring up the pill.
pub fn kept_session(item_id: &str) -> LaunchSession {
    LaunchSession {
        msg_type: "launch_session".into(),
        item_id: item_id.to_string(),
        phase: "ready".into(),
        reason: None,
        blocked_by: Vec::new(),
        action: None,
        profile: None,
        release_at: None,
    }
}

/// What Play on a game does with the launch already there for it (`mine`, if
/// it is this game's), `active` if it is the one messages are taken for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagePlay {
    /// The PC is ready for it: stream now.
    Dispatch,
    /// It is getting ready: stream when it is.
    Wait,
    /// Claim it (again), and stream once that is ready.
    Start,
}

pub fn page_play(mine: Option<&LaunchSession>, active: bool) -> PagePlay {
    // A claim kept after Back (see `kept_session`) is counting down to being
    // let go: streaming on it would lose the GPU mid-game. Claiming again
    // stops the countdown, and is instant as the PC is up.
    let kept = |s: &LaunchSession| s.release_at.is_some() || (s.phase == "ready" && s.action.is_none());
    match mine {
        Some(s) if kept(s) => PagePlay::Start,
        Some(s) if active && s.phase == "ready" && s.action.is_some() => PagePlay::Dispatch,
        Some(s) if active && s.phase != "failed" => PagePlay::Wait,
        _ => PagePlay::Start,
    }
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

/// The game to keep as a kept launch (see `kept_session`) once its stream has
/// ended, whether by itself or from the in-game menu: the backend then counts
/// its claim down as after Back, and following it shows the pill. Only a
/// stream that was up (`started`), and only when nothing else is being
/// followed (`launch`, `active`): `last` is what was launched last.
pub fn kept_after_stream(
    started: bool,
    launch: Option<&LaunchSession>,
    active: Option<&str>,
    last: Option<&str>,
) -> Option<String> {
    (started && launch.is_none() && active.is_none()).then_some(last?).map(str::to_string)
}
