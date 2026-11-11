//! The gamepads the TV sees, as the shell reports them, for the launch
//! screen's check-in: a slot per pad (P1, P2, …) that lights when someone
//! presses a button on it. It only watches; the same presses still steer.

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// What the shell says of the pads through `window.__HOMEPLAYER_PAD__`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PadEvent {
    /// The slots connected now, after one came or went.
    Connected(Vec<u8>),
    /// Someone pressed a button on this slot's pad.
    Pressed(u8),
}

pub fn parse_pad_event(evt: &JsValue) -> Option<PadEvent> {
    let get = |key: &str| js_sys::Reflect::get(evt, &JsValue::from_str(key)).ok();
    match get("kind")?.as_string()?.as_str() {
        "connected" => {
            let slots = get("slots").filter(|s| s.is_array())?;
            Some(PadEvent::Connected(
                js_sys::Array::from(&slots).iter().filter_map(|s| s.as_f64()).map(|s| s as u8).collect(),
            ))
        }
        "pressed" => Some(PadEvent::Pressed(get("slot")?.as_f64()? as u8)),
        _ => None,
    }
}

/// The pads connected, and those checked in for this launch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pads {
    pub connected: Vec<u8>,
    pub ready: Vec<u8>,
}

impl Pads {
    pub fn apply(&mut self, event: PadEvent) {
        match event {
            // Ready is kept for a pad that drops off: it's still that player
            // when it comes back during the same launch.
            PadEvent::Connected(slots) => self.connected = slots,
            PadEvent::Pressed(slot) => {
                // A press is from a pad that is there, heard of or not.
                if !self.connected.contains(&slot) {
                    self.connected.push(slot);
                    self.connected.sort_unstable();
                }
                if !self.ready.contains(&slot) {
                    self.ready.push(slot);
                }
            }
        }
    }

    /// A new launch checks everyone in afresh.
    pub fn new_launch(&mut self) {
        self.ready.clear();
    }
}

/// Install window.__HOMEPLAYER_PAD__, which the shell calls, and ask it
/// which pads are already there: they connected before this page opened.
pub fn register_pads(on_event: impl Fn(PadEvent) + Clone + 'static) {
    let Some(win) = web_sys::window() else { return };
    let on = on_event.clone();
    let cb = Closure::<dyn Fn(JsValue)>::new(move |evt: JsValue| {
        if let Some(event) = parse_pad_event(&evt) {
            on(event);
        }
    });
    let _ = js_sys::Reflect::set(&win, &"__HOMEPLAYER_PAD__".into(), cb.as_ref());
    cb.forget();
    spawn_local(async move {
        if let Some(slots) = crate::bridge::gamepads().await {
            on_event(PadEvent::Connected(slots));
        }
    });
}
