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

/// Backing out of an app leaves the window hold dismissing what opens for a
/// while; a launch nothing holds for must not open into that, unseen.
#[wasm_bindgen_test]
async fn a_native_launch_nothing_holds_for_is_never_dismissed() {
    use home_player_web::dispatch::{dispatch, DispatchOutcome};
    js_sys::eval(
        r#"
        window.__dispatchCalls = [];
        window.__HOMEPLAYER_BRIDGE__ = {
            capabilities: () => ["exec"],
            launch: (a) => { window.__dispatchCalls.push("launch " + a.value); return Promise.resolve(); },
            reveal: () => { window.__dispatchCalls.push("reveal"); return Promise.resolve(); },
        };
        "#,
    )
    .unwrap();
    let a = Action { action_type: ActionType::Exec, value: "android-launch org.example".into() };
    assert_eq!(dispatch(&a).await, Ok(DispatchOutcome::Launched));
    let list = js_sys::eval("window.__dispatchCalls.splice(0)").unwrap();
    let calls: Vec<String> = js_sys::Array::from(&list).iter().filter_map(|v| v.as_string()).collect();
    assert_eq!(calls, vec!["reveal", "launch android-launch org.example"]);
    js_sys::eval("delete window.__HOMEPLAYER_BRIDGE__").unwrap();
}
