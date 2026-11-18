use home_player_web::nav::Direction;
use home_player_web::player_keys::{player_key, AUDIO_COLUMN, CONTROLS_SCOPE, PANEL_SCOPE, SUBS_COLUMN, seek_target, start_gap_skip, PlayerKey, SEEK_STEP_S};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn left_and_right_seek_the_film() {
    assert_eq!(player_key(Direction::Left, false, false), PlayerKey::Seek(-SEEK_STEP_S));
    assert_eq!(player_key(Direction::Right, false, false), PlayerKey::Seek(SEEK_STEP_S));
}

#[wasm_bindgen_test]
fn select_pauses_and_back_closes() {
    assert_eq!(player_key(Direction::Select, false, false), PlayerKey::TogglePause);
    assert_eq!(player_key(Direction::Back, false, false), PlayerKey::Close);
}

#[wasm_bindgen_test]
fn up_reaches_the_buttons_and_menu_opens_the_panel() {
    assert_eq!(player_key(Direction::Up, false, false), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Down, false, false), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Menu, false, false), PlayerKey::OpenPanel);
}

#[wasm_bindgen_test]
fn on_the_buttons_arrows_walk_them_and_down_leaves() {
    assert_eq!(player_key(Direction::Left, false, true), PlayerKey::StepControls(Direction::Left));
    assert_eq!(player_key(Direction::Right, false, true), PlayerKey::StepControls(Direction::Right));
    assert_eq!(player_key(Direction::Select, false, true), PlayerKey::ActivateControl);
    assert_eq!(player_key(Direction::Down, false, true), PlayerKey::LeaveControls);
    assert_eq!(player_key(Direction::Back, false, true), PlayerKey::LeaveControls);
    assert_eq!(player_key(Direction::Menu, false, true), PlayerKey::OpenPanel);
}

#[wasm_bindgen_test]
fn an_open_menu_takes_every_key() {
    assert_eq!(player_key(Direction::Down, true, false), PlayerKey::StepMenu(Direction::Down));
    assert_eq!(player_key(Direction::Up, true, true), PlayerKey::StepMenu(Direction::Up));
    assert_eq!(player_key(Direction::Left, true, false), PlayerKey::SwitchColumn(Direction::Left));
    assert_eq!(player_key(Direction::Right, true, false), PlayerKey::SwitchColumn(Direction::Right));
    assert_eq!(player_key(Direction::Select, true, false), PlayerKey::ActivateMenu);
    assert_eq!(player_key(Direction::Back, true, false), PlayerKey::CloseMenu);
    assert_eq!(player_key(Direction::Menu, true, false), PlayerKey::CloseMenu);
}

#[wasm_bindgen_test]
fn seeking_stays_inside_the_film() {
    assert_eq!(seek_target(5.0, -SEEK_STEP_S, 100.0), 0.0);
    assert_eq!(seek_target(50.0, SEEK_STEP_S, 100.0), 50.0 + SEEK_STEP_S);
    // Not past the end, or the film ends at once.
    assert_eq!(seek_target(95.0, SEEK_STEP_S, 100.0), 99.0);
    // A stream with no length yet only goes back.
    assert_eq!(seek_target(50.0, SEEK_STEP_S, f64::NAN), 50.0 + SEEK_STEP_S);
}

#[wasm_bindgen_test]
fn scopes_name_the_capsule_and_panel() {
    assert_eq!(CONTROLS_SCOPE, ".player-capsule");
    assert_eq!(PANEL_SCOPE, ".track-panel");
    assert_eq!(AUDIO_COLUMN, ".track-panel .track-col-audio");
    assert_eq!(SUBS_COLUMN, ".track-panel .track-col-subs");
}

// A resume point a fraction of a second before the first keyframe Jellyfin
// cut at (Sense and Sensibility: 198.368 vs 198.655) leaves a held, paused
// video stuck at HAVE_METADATA. It must be moved onto the data.
#[wasm_bindgen_test]
fn a_playhead_just_before_the_buffered_data_moves_onto_it() {
    assert_eq!(start_gap_skip(198.368, &[(198.655, 252.181)]), Some(198.655));
}

#[wasm_bindgen_test]
fn a_playhead_inside_the_buffered_data_stays() {
    assert_eq!(start_gap_skip(4560.693, &[(4555.01, 4564.48)]), None);
    assert_eq!(start_gap_skip(198.655, &[(198.655, 252.181)]), None);
}

#[wasm_bindgen_test]
fn nothing_buffered_or_data_far_ahead_is_left_alone() {
    assert_eq!(start_gap_skip(198.368, &[]), None);
    assert_eq!(start_gap_skip(100.0, &[(110.0, 140.0)]), None);
    assert_eq!(start_gap_skip(150.0, &[(110.0, 140.0)]), None);
}

#[wasm_bindgen_test]
fn the_nearest_range_ahead_is_the_one_used() {
    assert_eq!(start_gap_skip(9.5, &[(0.0, 5.0), (10.0, 20.0), (10.5, 30.0)]), Some(10.0));
}
