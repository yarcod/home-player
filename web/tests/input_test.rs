use home_player_web::input::{key_to_direction, parse_input_event};
use home_player_web::nav::{move_focus, Direction, Focus, Grid};
use wasm_bindgen::JsValue;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn evt(dir: &str, source: &str) -> JsValue {
    let o = js_sys::Object::new();
    js_sys::Reflect::set(&o, &"dir".into(), &dir.into()).unwrap();
    js_sys::Reflect::set(&o, &"source".into(), &source.into()).unwrap();
    o.into()
}

#[wasm_bindgen_test]
fn parses_gamepad_event() {
    assert_eq!(parse_input_event(&evt("up", "gamepad")), Some(Direction::Up));
    assert_eq!(parse_input_event(&evt("select", "cec")), Some(Direction::Select));
    // Spec R7: shells forward gamepad Y / CEC info as dir:"info".
    assert_eq!(parse_input_event(&evt("info", "gamepad")), Some(Direction::Info));
}

#[wasm_bindgen_test]
fn ignores_unknown_dir() {
    assert_eq!(parse_input_event(&evt("twist", "key")), None);
}

#[wasm_bindgen_test]
fn maps_keyboard_keys() {
    assert_eq!(key_to_direction("ArrowUp"), Some(Direction::Up));
    assert_eq!(key_to_direction("ArrowDown"), Some(Direction::Down));
    assert_eq!(key_to_direction("ArrowLeft"), Some(Direction::Left));
    assert_eq!(key_to_direction("ArrowRight"), Some(Direction::Right));
    assert_eq!(key_to_direction("Enter"), Some(Direction::Select));
    assert_eq!(key_to_direction("Escape"), Some(Direction::Back));
    assert_eq!(key_to_direction("Backspace"), Some(Direction::Back));
    assert_eq!(key_to_direction("i"), Some(Direction::Info));
    assert_eq!(key_to_direction("I"), Some(Direction::Info));
    assert_eq!(key_to_direction("a"), None);
}

// --- media transport --------------------------------------------------------

#[wasm_bindgen_test]
fn space_is_play_pause() {
    assert_eq!(key_to_direction(" "), Some(Direction::PlayPause));
}

#[wasm_bindgen_test]
fn the_usual_video_shortcuts_also_toggle() {
    // k is what every video site trains people on; MediaPlayPause is what a
    // remote or headset transport key sends.
    assert_eq!(key_to_direction("k"), Some(Direction::PlayPause));
    assert_eq!(key_to_direction("K"), Some(Direction::PlayPause));
    assert_eq!(key_to_direction("MediaPlayPause"), Some(Direction::PlayPause));
}

#[wasm_bindgen_test]
fn play_pause_is_not_confused_with_select() {
    // Enter must stay activation: on a remote, OK and play/pause are
    // different buttons and conflating them makes Enter unusable in menus.
    assert_eq!(key_to_direction("Enter"), Some(Direction::Select));
}

#[wasm_bindgen_test]
fn play_pause_never_moves_focus() {
    // Space while a video plays must not scroll the homescreen underneath.
    let grid = Grid::new(vec![3, 3]);
    let f = Focus { row: 1, col: 2, on_hero: false };
    assert_eq!(move_focus(&grid, f, Direction::PlayPause), f);
}

#[wasm_bindgen_test]
fn shell_can_forward_play_pause_over_the_input_channel() {
    // The shell speaks the same vocabulary, so a remote's transport key can
    // arrive the same way its d-pad does.
    assert_eq!(Direction::from_str("play_pause"), Some(Direction::PlayPause));
}
