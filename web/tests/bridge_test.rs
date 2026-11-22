use home_player_web::bridge::{host_capabilities, install_browser_stub_if_absent, launch};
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
fn app_event_parsed() {
    use home_player_web::app_events::{parse_app_event, parse_app_launch, register_app_events, AppEvent};
    use std::cell::RefCell;
    use std::rc::Rc;

    let ready = js_sys::JSON::parse(r#"{"event":"ready"}"#).unwrap();
    assert_eq!(parse_app_event(&ready), Some(AppEvent::Ready));
    let failed = js_sys::JSON::parse(r#"{"event":"failed","reason":"boot-timeout"}"#).unwrap();
    assert_eq!(parse_app_event(&failed), Some(AppEvent::Failed("boot-timeout".into())));
    let bare = js_sys::JSON::parse(r#"{"event":"failed"}"#).unwrap();
    assert_eq!(parse_app_event(&bare), Some(AppEvent::Failed(String::new())));
    let other = js_sys::JSON::parse(r#"{"event":"started"}"#).unwrap();
    assert_eq!(parse_app_event(&other), None);
    // It names the launch it answers, if the shell says.
    let named = js_sys::JSON::parse(r#"{"event":"ready","launch":"android-launch se.svt.android.svtplay"}"#).unwrap();
    assert_eq!(parse_app_launch(&named).as_deref(), Some("android-launch se.svt.android.svtplay"));
    assert_eq!(parse_app_launch(&ready), None);

    // The shell calls the global it installs.
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    register_app_events(move |ev, launch| sink.borrow_mut().push((ev, launch)));
    let win = web_sys::window().unwrap();
    let f: js_sys::Function = js_sys::Reflect::get(&win, &"__HOMEPLAYER_APP__".into())
        .unwrap()
        .into();
    f.call1(&wasm_bindgen::JsValue::NULL, &named).unwrap();
    f.call1(&wasm_bindgen::JsValue::NULL, &failed).unwrap();
    assert_eq!(
        *seen.borrow(),
        vec![
            (AppEvent::Ready, Some("android-launch se.svt.android.svtplay".to_string())),
            (AppEvent::Failed("boot-timeout".into()), None),
        ]
    );
}

#[wasm_bindgen_test]
async fn hold_and_reveal_reach_the_bridge_and_are_harmless_without_one() {
    use home_player_web::bridge::{hold_front, reveal};
    let win = web_sys::window().unwrap();
    // A browser tab has neither; nothing happens and nothing throws.
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
    install_browser_stub_if_absent();
    hold_front(true).await;
    reveal().await;

    let calls = js_sys::Array::new();
    js_sys::Reflect::set(&win, &"__hpCalls".into(), &calls).unwrap();
    let shell = js_sys::Function::new_no_args(
        "return {
            holdFront: function (hold) { window.__hpCalls.push('hold:' + hold); return Promise.resolve(); },
            reveal: function () { window.__hpCalls.push('reveal'); return Promise.resolve(); },
        };",
    )
    .call0(&wasm_bindgen::JsValue::NULL)
    .unwrap();
    js_sys::Reflect::set(&win, &"__HOMEPLAYER_BRIDGE__".into(), &shell).unwrap();
    hold_front(true).await;
    hold_front(false).await;
    reveal().await;
    let got: Vec<String> = calls.iter().filter_map(|v| v.as_string()).collect();
    assert_eq!(got, vec!["hold:true", "hold:false", "reveal"]);
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
}

#[wasm_bindgen_test]
async fn watch_pads_reaches_the_bridge_and_is_harmless_without_one() {
    use home_player_web::bridge::watch_pads;
    let win = web_sys::window().unwrap();
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
    install_browser_stub_if_absent();
    watch_pads(true).await;

    let calls = js_sys::Array::new();
    js_sys::Reflect::set(&win, &"__hpCalls".into(), &calls).unwrap();
    let shell = js_sys::Function::new_no_args(
        "return { watchPads: function (on) { window.__hpCalls.push('watch:' + on); return Promise.resolve(); } };",
    )
    .call0(&wasm_bindgen::JsValue::NULL)
    .unwrap();
    js_sys::Reflect::set(&win, &"__HOMEPLAYER_BRIDGE__".into(), &shell).unwrap();
    watch_pads(true).await;
    watch_pads(false).await;
    let got: Vec<String> = calls.iter().filter_map(|v| v.as_string()).collect();
    assert_eq!(got, vec!["watch:true", "watch:false"]);
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
}

#[wasm_bindgen_test]
async fn set_refresh_passes_the_rate_or_null_and_only_where_it_exists() {
    use home_player_web::bridge::{can_set_refresh, set_refresh};
    let win = web_sys::window().unwrap();
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
    install_browser_stub_if_absent();
    assert!(!can_set_refresh(), "a browser tab can't");
    set_refresh(Some(24.0)).await;

    let shell = js_sys::Function::new_no_args(
        "window.__refresh = [];
         return { setRefresh: function (fps) { window.__refresh.push(fps); return Promise.resolve(); } };",
    )
    .call0(&wasm_bindgen::JsValue::NULL)
    .unwrap();
    js_sys::Reflect::set(&win, &"__HOMEPLAYER_BRIDGE__".into(), &shell).unwrap();
    assert!(can_set_refresh());
    set_refresh(Some(23.976)).await;
    set_refresh(None).await;
    let calls = js_sys::Array::from(&js_sys::Reflect::get(&win, &"__refresh".into()).unwrap());
    assert_eq!(calls.get(0).as_f64(), Some(23.976));
    assert!(calls.get(1).is_null(), "null puts it back to 60");
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
}
