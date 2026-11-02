//! What the shell reports about a Moonlight stream.

use wasm_bindgen::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    Started,
    Ended { clean: bool, started: bool },
}

pub fn parse_stream_event(evt: &JsValue) -> Option<StreamEvent> {
    let get = |key: &str| js_sys::Reflect::get(evt, &JsValue::from_str(key)).ok();
    match get("event")?.as_string()?.as_str() {
        "started" => Some(StreamEvent::Started),
        "ended" => Some(StreamEvent::Ended {
            clean: get("code").and_then(|c| c.as_f64()) == Some(0.0),
            started: get("started").and_then(|s| s.as_bool()).unwrap_or(false),
        }),
        _ => None,
    }
}

/// Install window.__HOMEPLAYER_STREAM__, which the shell calls.
pub fn register_stream_events(on_event: impl Fn(StreamEvent) + 'static) {
    let Some(win) = web_sys::window() else { return };
    let cb = Closure::<dyn Fn(JsValue)>::new(move |evt: JsValue| {
        if let Some(event) = parse_stream_event(&evt) {
            on_event(event);
        }
    });
    let _ = js_sys::Reflect::set(&win, &"__HOMEPLAYER_STREAM__".into(), cb.as_ref());
    cb.forget();
}
