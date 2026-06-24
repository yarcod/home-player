use home_player_web::input::{key_to_direction, parse_input_event};
use home_player_web::nav::Direction;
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
