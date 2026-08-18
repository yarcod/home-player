//! Session-history integration for Back.
//!
//! The TV shell delivers Back as an input event, but two important cases never
//! reach the keyboard handler: a browser's own Back button, and an Android
//! WebView's BACK key, which the system routes into session history. Parking a
//! spare history entry gives those something to pop, and re-parking after each
//! pop means the UI keeps unwinding instead of navigating away from the app.

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::PopStateEvent;

/// Marker for the entry we park, so we never consume somebody else's.
const PARKED: &str = "home-player-layer";

fn park() {
    if let Some(win) = web_sys::window() {
        if let Ok(history) = win.history() {
            let _ = history.push_state_with_url(&JsValue::from_str(PARKED), "", None);
        }
    }
}

/// Install the handler. `close_topmost` returns true when it actually closed
/// something; when it returns false there is nothing left to unwind and the
/// pop is allowed to leave the page.
pub fn install_back_handler<F>(close_topmost: F)
where
    F: Fn() -> bool + 'static,
{
    let win = match web_sys::window() {
        Some(w) => w,
        None => return,
    };

    park();

    let cb = Closure::<dyn Fn(PopStateEvent)>::new(move |_e: PopStateEvent| {
        if close_topmost() {
            // Something was open and is now closed; park another entry so the
            // next Back has one to consume too.
            park();
        }
    });
    let _ = win.add_event_listener_with_callback("popstate", cb.as_ref().unchecked_ref());
    cb.forget();
}
