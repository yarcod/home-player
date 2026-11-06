//! Whether anyone can see the page. Every frame of motion costs the TV a full
//! repaint of its frosted panels, so motion nobody can see is held.
//!
//! The kiosk stays mapped while a game or an Android app is in front of it, so
//! visibility alone never changes there: losing the focus is what says so.

use leptos::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

/// Nobody is watching: the page is hidden, or another window has the focus.
pub fn is_away(visible: bool, focused: bool) -> bool {
    !visible || !focused
}

/// True while the page is hidden or another window is in front. Starts as
/// watched, as some compositors never focus a kiosk window until its first input.
pub fn away() -> Signal<bool> {
    let visible = create_rw_signal(true);
    let focused = create_rw_signal(true);
    let Some(win) = web_sys::window() else {
        return Signal::derive(|| false);
    };
    let on_visibility = Closure::<dyn Fn()>::new(move || {
        let shown = gloo_utils::document().visibility_state() == web_sys::VisibilityState::Visible;
        visible.set(shown);
    });
    let _ = gloo_utils::document()
        .add_event_listener_with_callback("visibilitychange", on_visibility.as_ref().unchecked_ref());
    on_visibility.forget();
    for (event, state) in [("focus", true), ("blur", false)] {
        let on_change = Closure::<dyn Fn()>::new(move || focused.set(state));
        let _ = win.add_event_listener_with_callback(event, on_change.as_ref().unchecked_ref());
        on_change.forget();
    }
    Signal::derive(move || is_away(visible.get(), focused.get()))
}
