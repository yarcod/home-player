use home_player_web::launch_flow::{classify_launch_msg, LaunchMsgAction};
use home_player_web::model::{Action, ActionType, LaunchSession};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn session(item_id: &str, phase: &str, action: Option<Action>) -> LaunchSession {
    LaunchSession {
        msg_type: "launch_session".into(),
        item_id: item_id.into(),
        phase: phase.into(),
        reason: None,
        blocked_by: Vec::new(),
        action,
    }
}

fn moonlight_action() -> Action {
    Action { action_type: ActionType::Moonlight, value: "gaming\tElden Ring".into() }
}

#[wasm_bindgen_test]
fn stale_item_while_another_is_active_is_ignored() {
    let s = session("game-a", "ready", Some(moonlight_action()));
    assert_eq!(classify_launch_msg(Some("game-b"), &s), LaunchMsgAction::Ignore);
}

#[wasm_bindgen_test]
fn no_active_launch_is_ignored() {
    let s = session("game-a", "allocating", None);
    assert_eq!(classify_launch_msg(None, &s), LaunchMsgAction::Ignore);
}

#[wasm_bindgen_test]
fn active_progress_phase_is_shown() {
    let s = session("game-a", "allocating", None);
    assert_eq!(classify_launch_msg(Some("game-a"), &s), LaunchMsgAction::Show);
}

#[wasm_bindgen_test]
fn active_pending_confirmation_is_shown() {
    let s = session("game-a", "pending_confirmation", None);
    assert_eq!(classify_launch_msg(Some("game-a"), &s), LaunchMsgAction::Show);
}

#[wasm_bindgen_test]
fn active_ready_with_action_dispatches() {
    let s = session("game-a", "ready", Some(moonlight_action()));
    assert_eq!(classify_launch_msg(Some("game-a"), &s), LaunchMsgAction::Dispatch);
}

#[wasm_bindgen_test]
fn active_ready_without_action_is_shown_not_dispatched() {
    let s = session("game-a", "ready", None);
    assert_eq!(classify_launch_msg(Some("game-a"), &s), LaunchMsgAction::Show);
}

#[wasm_bindgen_test]
fn active_failed_is_shown_terminal() {
    let s = session("game-a", "failed", None);
    assert_eq!(classify_launch_msg(Some("game-a"), &s), LaunchMsgAction::ShowTerminal);
}

#[wasm_bindgen_test]
fn failed_for_a_non_active_item_is_ignored() {
    let s = session("game-a", "failed", None);
    assert_eq!(classify_launch_msg(Some("game-b"), &s), LaunchMsgAction::Ignore);
}
