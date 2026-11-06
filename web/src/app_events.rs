//! What the shell reports about an Android app it launched.

use wasm_bindgen::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    /// The app has drawn, so revealing it shows the app itself.
    Ready,
    /// It never came up; the launcher's reason, such as `not-installed`.
    Failed(String),
}

pub fn parse_app_event(evt: &JsValue) -> Option<AppEvent> {
    let get = |key: &str| js_sys::Reflect::get(evt, &JsValue::from_str(key)).ok();
    match get("event")?.as_string()?.as_str() {
        "ready" => Some(AppEvent::Ready),
        "failed" => Some(AppEvent::Failed(
            get("reason").and_then(|r| r.as_string()).unwrap_or_default(),
        )),
        _ => None,
    }
}

/// The launch an event answers: the `exec` value the app was started with.
pub fn parse_app_launch(evt: &JsValue) -> Option<String> {
    js_sys::Reflect::get(evt, &JsValue::from_str("launch")).ok()?.as_string()
}

/// Install window.__HOMEPLAYER_APP__, which the shell calls, handing on each
/// event with the launch it answers, if it says.
pub fn register_app_events(on_event: impl Fn(AppEvent, Option<String>) + 'static) {
    let Some(win) = web_sys::window() else { return };
    let cb = Closure::<dyn Fn(JsValue)>::new(move |evt: JsValue| {
        if let Some(event) = parse_app_event(&evt) {
            on_event(event, parse_app_launch(&evt));
        }
    });
    let _ = js_sys::Reflect::set(&win, &"__HOMEPLAYER_APP__".into(), cb.as_ref());
    cb.forget();
}
