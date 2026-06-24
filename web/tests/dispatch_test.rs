use home_player_web::dispatch::{classify, Intent};
use home_player_web::model::{Action, ActionType};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn url_action_classifies_as_play() {
    let a = Action { action_type: ActionType::Url, value: "https://x/s.m3u8".into() };
    assert_eq!(classify(&a), Intent::PlayVideo("https://x/s.m3u8".into()));
}

#[wasm_bindgen_test]
fn details_action_classifies_as_open_details() {
    let a = Action { action_type: ActionType::Details, value: "jellyfin:movie:abc".into() };
    assert_eq!(classify(&a), Intent::OpenDetails("jellyfin:movie:abc".into()));
}

#[wasm_bindgen_test]
fn exec_action_classifies_as_native() {
    let a = Action { action_type: ActionType::Exec, value: "firefox".into() };
    assert_eq!(classify(&a), Intent::Native);
}

#[wasm_bindgen_test]
fn moonlight_action_classifies_as_native() {
    let a = Action { action_type: ActionType::Moonlight, value: "app-7".into() };
    assert_eq!(classify(&a), Intent::Native);
}
