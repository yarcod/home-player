use home_player_web::launch_flow::{
    classify_launch_msg, clear_waking, launch_input_action, note_waking, page_back, pc_status_line, profile_mismatch,
    waking_since, LaunchInputAction, LaunchMsgAction, PageBack,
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
        profile: None,
        release_at: None,
    }
}

fn moonlight_action() -> Action {
    Action { action_type: ActionType::Moonlight, value: "gaming\tElden Ring".into() }
}

#[wasm_bindgen_test]
fn stale_item_while_another_is_active_is_ignored() {
    let s = session("game-a", "ready", Some(moonlight_action()));
    assert_eq!(classify_launch_msg(Some("game-b"), &s, true), LaunchMsgAction::Ignore);
}

#[wasm_bindgen_test]
fn no_active_launch_is_ignored() {
    let s = session("game-a", "allocating", None);
    assert_eq!(classify_launch_msg(None, &s, true), LaunchMsgAction::Ignore);
}

#[wasm_bindgen_test]
fn active_progress_phase_is_shown() {
    let s = session("game-a", "allocating", None);
    assert_eq!(classify_launch_msg(Some("game-a"), &s, true), LaunchMsgAction::Show);
}

#[wasm_bindgen_test]
fn active_pending_confirmation_is_shown() {
    let s = session("game-a", "pending_confirmation", None);
    assert_eq!(classify_launch_msg(Some("game-a"), &s, true), LaunchMsgAction::Show);
}

#[wasm_bindgen_test]
fn active_ready_with_action_dispatches() {
    let s = session("game-a", "ready", Some(moonlight_action()));
    assert_eq!(classify_launch_msg(Some("game-a"), &s, true), LaunchMsgAction::Dispatch);
}

#[wasm_bindgen_test]
fn active_ready_without_action_is_shown_not_dispatched() {
    let s = session("game-a", "ready", None);
    assert_eq!(classify_launch_msg(Some("game-a"), &s, true), LaunchMsgAction::Show);
}

#[wasm_bindgen_test]
fn active_failed_is_shown_terminal() {
    let s = session("game-a", "failed", None);
    assert_eq!(classify_launch_msg(Some("game-a"), &s, true), LaunchMsgAction::ShowTerminal);
}

#[wasm_bindgen_test]
fn failed_for_a_non_active_item_is_ignored() {
    let s = session("game-a", "failed", None);
    assert_eq!(classify_launch_msg(Some("game-b"), &s, true), LaunchMsgAction::Ignore);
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

#[wasm_bindgen_test]
fn pc_status_line_waking() {
    home_player_web::i18n::set_language("en");
    let s = session("game-a", "waking_vm", None);
    assert_eq!(
        pc_status_line(Some(&s), 120.0, Some(100.0)).as_deref(),
        Some("Getting the gaming PC ready · about 70 s")
    );
    // Never below nothing, however long it takes.
    assert_eq!(
        pc_status_line(Some(&s), 400.0, Some(100.0)).as_deref(),
        Some("Getting the gaming PC ready · about 0 s")
    );
}

#[wasm_bindgen_test]
fn pc_status_line_ready() {
    home_player_web::i18n::set_language("en");
    let s = session("game-a", "ready", Some(moonlight_action()));
    assert_eq!(pc_status_line(Some(&s), 0.0, None).as_deref(), Some("Gaming PC ready"));
    // Only waking counts down.
    let s = session("game-a", "allocating", None);
    let line = pc_status_line(Some(&s), 120.0, Some(100.0)).unwrap();
    assert!(!line.chars().any(|c| c.is_ascii_digit()), "{line}");
    // Prompts speak for themselves; nothing's going on with no session.
    assert_eq!(pc_status_line(Some(&session("game-a", "pending_confirmation", None)), 0.0, None), None);
    assert_eq!(pc_status_line(None, 0.0, None), None);
}

#[wasm_bindgen_test]
fn profile_mismatch_cases() {
    assert!(profile_mismatch("Q-24C", Some("Q-8C")));
    assert!(!profile_mismatch("Q-24C", Some("Q-24C")));
    assert!(!profile_mismatch("Q-24C", None));
}

#[wasm_bindgen_test]
fn classify_ready_waits_for_play() {
    let s = session("game-a", "ready", Some(moonlight_action()));
    assert_eq!(classify_launch_msg(Some("game-a"), &s, false), LaunchMsgAction::Show);
    assert_eq!(classify_launch_msg(Some("game-a"), &s, true), LaunchMsgAction::Dispatch);
}

#[wasm_bindgen_test]
fn back_from_a_game_page_keeps_a_granted_claim_only() {
    assert_eq!(page_back(None), PageBack::Close);
    for phase in ["allocating", "reconfiguring_gpu", "waking_vm", "starting_stream", "ready"] {
        assert_eq!(page_back(Some(&session("game-a", phase, None))), PageBack::Leave, "phase={phase}");
    }
    for phase in ["pending_confirmation", "app_running", "failed"] {
        assert_eq!(page_back(Some(&session("game-a", phase, None))), PageBack::Cancel, "phase={phase}");
    }
}

#[wasm_bindgen_test]
fn the_countdown_is_the_pcs_not_the_games() {
    home_player_web::i18n::set_language("en");
    clear_waking();
    // Waking for A; Back, then B's page opens 30 s in.
    note_waking(&session("game-a", "waking_vm", None), 1000.0);
    note_waking(&session("game-b", "allocating", None), 1030.0);
    let b = session("game-b", "waking_vm", None);
    note_waking(&b, 1030.0);
    assert_eq!(
        pc_status_line(Some(&b), 1030.0, waking_since()).as_deref(),
        Some("Getting the gaming PC ready · about 60 s")
    );
    // A resize restarts the PC: its next wake counts afresh.
    note_waking(&session("game-b", "reconfiguring_gpu", None), 1040.0);
    assert_eq!(waking_since(), None);
    note_waking(&b, 1100.0);
    assert_eq!(waking_since(), Some(1100.0));
    // Up, or given up: nothing is waking.
    note_waking(&session("game-b", "ready", Some(moonlight_action())), 1150.0);
    assert_eq!(waking_since(), None);
    note_waking(&b, 1200.0);
    note_waking(&session("game-b", "failed", None), 1210.0);
    assert_eq!(waking_since(), None);
}

#[wasm_bindgen_test]
fn the_pc_status_line_and_mismatch_text_speak_swedish() {
    home_player_web::i18n::set_language("sv");
    let s = session("game-a", "waking_vm", None);
    assert_eq!(
        pc_status_line(Some(&s), 120.0, Some(100.0)).as_deref(),
        Some("Gör speldatorn redo · cirka 70 s")
    );
    let s = session("game-a", "ready", Some(moonlight_action()));
    assert_eq!(pc_status_line(Some(&s), 0.0, None).as_deref(), Some("Speldatorn är redo"));
    assert!(home_player_web::launch_flow::profile_mismatch_text().contains("grafikkortet"));
    home_player_web::i18n::set_language("en");
}
