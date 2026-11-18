use home_player_web::nav::Direction;
use home_player_web::player_keys::ChromeLayer::*;
use home_player_web::player_keys::{player_key, AUDIO_COLUMN, BAR_SELECTOR, CONTROLS_SCOPE, PANEL_SCOPE, SUBS_COLUMN, seek_target, start_gap_skip, PlayerKey, SEEK_STEP_S};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn a_clean_screen_seeks_with_the_strip_and_back_leaves() {
    assert_eq!(player_key(Direction::Left, Hidden), PlayerKey::SeekStrip(-SEEK_STEP_S));
    assert_eq!(player_key(Direction::Right, Hidden), PlayerKey::SeekStrip(SEEK_STEP_S));
    assert_eq!(player_key(Direction::Select, Hidden), PlayerKey::ToggleAndEnter);
    assert_eq!(player_key(Direction::Up, Hidden), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Down, Hidden), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Info, Hidden), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Menu, Hidden), PlayerKey::OpenPanel);
    assert_eq!(player_key(Direction::Back, Hidden), PlayerKey::Close);
}

#[wasm_bindgen_test]
fn the_strip_keeps_seeking_and_back_only_hides_it() {
    assert_eq!(player_key(Direction::Right, Strip), PlayerKey::SeekStrip(SEEK_STEP_S));
    assert_eq!(player_key(Direction::Select, Strip), PlayerKey::ToggleAndEnter);
    assert_eq!(player_key(Direction::Up, Strip), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Menu, Strip), PlayerKey::OpenPanel);
    assert_eq!(player_key(Direction::Back, Strip), PlayerKey::HideChrome);
}

#[wasm_bindgen_test]
fn a_bar_with_no_focus_seeks_plainly_and_back_hides_it() {
    assert_eq!(player_key(Direction::Left, Shown), PlayerKey::Seek(-SEEK_STEP_S));
    assert_eq!(player_key(Direction::Select, Shown), PlayerKey::ToggleAndEnter);
    assert_eq!(player_key(Direction::Down, Shown), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Back, Shown), PlayerKey::HideChrome);
}

#[wasm_bindgen_test]
fn on_the_buttons_arrows_walk_them_and_down_reaches_the_bar() {
    assert_eq!(player_key(Direction::Left, Buttons), PlayerKey::StepControls(Direction::Left));
    assert_eq!(player_key(Direction::Right, Buttons), PlayerKey::StepControls(Direction::Right));
    assert_eq!(player_key(Direction::Select, Buttons), PlayerKey::ActivateControl);
    assert_eq!(player_key(Direction::Up, Buttons), PlayerKey::Nothing);
    assert_eq!(player_key(Direction::Down, Buttons), PlayerKey::EnterBar);
    assert_eq!(player_key(Direction::Menu, Buttons), PlayerKey::OpenPanel);
    assert_eq!(player_key(Direction::Back, Buttons), PlayerKey::HideChrome);
}

#[wasm_bindgen_test]
fn on_the_bar_arrows_seek_and_up_goes_back_to_the_buttons() {
    assert_eq!(player_key(Direction::Left, Bar), PlayerKey::Seek(-SEEK_STEP_S));
    assert_eq!(player_key(Direction::Right, Bar), PlayerKey::Seek(SEEK_STEP_S));
    assert_eq!(player_key(Direction::Select, Bar), PlayerKey::TogglePause);
    assert_eq!(player_key(Direction::Up, Bar), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Down, Bar), PlayerKey::Nothing);
    assert_eq!(player_key(Direction::Menu, Bar), PlayerKey::OpenPanel);
    assert_eq!(player_key(Direction::Back, Bar), PlayerKey::HideChrome);
}

#[wasm_bindgen_test]
fn an_open_panel_takes_every_key() {
    assert_eq!(player_key(Direction::Down, Panel), PlayerKey::StepMenu(Direction::Down));
    assert_eq!(player_key(Direction::Up, Panel), PlayerKey::StepMenu(Direction::Up));
    assert_eq!(player_key(Direction::Left, Panel), PlayerKey::SwitchColumn(Direction::Left));
    assert_eq!(player_key(Direction::Right, Panel), PlayerKey::SwitchColumn(Direction::Right));
    assert_eq!(player_key(Direction::Select, Panel), PlayerKey::ActivateMenu);
    assert_eq!(player_key(Direction::Back, Panel), PlayerKey::CloseMenu);
    assert_eq!(player_key(Direction::Menu, Panel), PlayerKey::CloseMenu);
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
    assert_eq!(BAR_SELECTOR, ".player-capsule .capsule-bar");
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
