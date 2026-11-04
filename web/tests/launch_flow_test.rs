use home_player_web::launch_flow::{
    classify_launch_msg, launch_input_action, LaunchInputAction, LaunchMsgAction,
};
use home_player_web::model::{Action, ActionType, LaunchSession};
use home_player_web::nav::Direction;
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

#[wasm_bindgen_test]
fn select_during_pending_confirmation_confirms() {
    assert_eq!(
        launch_input_action("pending_confirmation", Direction::Select),
        LaunchInputAction::Confirm
    );
}

#[wasm_bindgen_test]
fn select_during_reconfiguring_gpu_is_swallowed() {
    assert_eq!(
        launch_input_action("reconfiguring_gpu", Direction::Select),
        LaunchInputAction::Swallow
    );
}

#[wasm_bindgen_test]
fn select_during_allocating_is_swallowed() {
    assert_eq!(
        launch_input_action("allocating", Direction::Select),
        LaunchInputAction::Swallow
    );
}

#[wasm_bindgen_test]
fn select_during_failed_is_swallowed() {
    assert_eq!(
        launch_input_action("failed", Direction::Select),
        LaunchInputAction::Swallow
    );
}

#[wasm_bindgen_test]
fn back_cancels_regardless_of_phase() {
    for phase in ["allocating", "pending_confirmation", "reconfiguring_gpu", "waking_vm", "starting_stream", "failed"] {
        assert_eq!(
            launch_input_action(phase, Direction::Back),
            LaunchInputAction::Cancel,
            "phase={phase}"
        );
    }
}

#[wasm_bindgen_test]
fn directional_and_info_input_is_always_swallowed() {
    for dir in [Direction::Up, Direction::Down, Direction::Left, Direction::Right, Direction::Info] {
        assert_eq!(
            launch_input_action("pending_confirmation", dir),
            LaunchInputAction::Swallow,
            "dir={dir:?}"
        );
    }
}

#[wasm_bindgen_test]
fn home_cancels_regardless_of_phase() {
    // Going home abandons the launch, exactly as Back does.
    for phase in ["allocating", "pending_confirmation", "starting_stream", "failed"] {
        assert_eq!(
            launch_input_action(phase, Direction::Home),
            LaunchInputAction::Cancel,
            "phase={phase}"
        );
    }
}
