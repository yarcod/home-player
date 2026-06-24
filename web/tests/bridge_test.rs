use home_player_web::bridge::{host_capabilities, install_browser_stub_if_absent, launch, pick_gpu_profile};
use home_player_web::config::Capability;
use home_player_web::model::{Action, ActionType};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn stub_advertises_play_video_plus_universal_details() {
    // Ensure no host bridge: remove any existing then install stub.
    // The stub advertises only ["play_video"]; host_capabilities always adds Details (spec R5).
    let win = web_sys::window().unwrap();
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
    install_browser_stub_if_absent();
    assert_eq!(host_capabilities(), vec![Capability::PlayVideo, Capability::Details]);
}

#[wasm_bindgen_test]
async fn stub_launch_rejects() {
    let win = web_sys::window().unwrap();
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
    install_browser_stub_if_absent();
    let action = Action { action_type: ActionType::Exec, value: "firefox".into() };
    assert!(launch(&action).await.is_err());
}

#[wasm_bindgen_test]
async fn stub_pick_gpu_profile_resolves_null() {
    let win = web_sys::window().unwrap();
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
    install_browser_stub_if_absent();
    assert_eq!(pick_gpu_profile("game-1").await, None);
}
