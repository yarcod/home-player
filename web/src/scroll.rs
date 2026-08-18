//! Keep the focused card on screen.
//!
//! Spatial navigation moves an index, not the viewport, so focus could walk
//! off the bottom of the page or past the end of a row and carry on moving
//! invisibly. Nothing in the DOM scrolls on its own here: rows scroll
//! horizontally inside their own track and the page scrolls vertically, so the
//! focused element has to ask for both.

use std::cell::Cell;

use wasm_bindgen::JsCast;
use web_sys::{ScrollBehavior, ScrollIntoViewOptions, ScrollLogicalPosition};

/// Fraction of the viewport at each edge that acts as a scroll zone.
pub const EDGE_FRACTION: f64 = 0.10;

thread_local! {
    /// Where the pointer was when it last moved focus; `None` when focus was
    /// last moved by a key.
    static POINTER_X: Cell<Option<i32>> = const { Cell::new(None) };
}

/// Focus moved because the pointer entered a card, at this x position.
pub fn note_pointer_focus(x: i32) {
    POINTER_X.with(|p| p.set(Some(x)));
}

/// Focus moved because of a key or remote press.
pub fn note_key_focus() {
    POINTER_X.with(|p| p.set(None));
}

/// Is `x` inside the scroll zone at either edge of a viewport `width` wide?
pub fn pointer_in_edge_zone(x: i32, width: f64) -> bool {
    if width <= 0.0 {
        return false;
    }
    let margin = width * EDGE_FRACTION;
    (x as f64) < margin || (x as f64) > width - margin
}

/// Whether the current focus change should scroll the view.
///
/// Keys always scroll: the focused card has to come to you, because you
/// cannot see where it went. The pointer is the opposite — you are already
/// looking at the thing you are pointing at, and centring it slides the card
/// out from under the cursor, which made cards near-impossible to click
/// anywhere but dead centre. So a hover only scrolls from the edge zone,
/// where scrolling is obviously what you are asking for.
pub fn should_scroll_for_focus() -> bool {
    let Some(x) = POINTER_X.with(|p| p.get()) else {
        return true; // key-driven
    };
    let width = web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    pointer_in_edge_zone(x, width)
}

/// Scroll whichever card currently has focus into view.
///
/// `block: nearest` scrolls vertically only when the card is actually out of
/// view, so simply moving along a row does not jerk the page up and down.
/// `inline: center` keeps the focused card mid-track horizontally, which is
/// what makes the next card along already visible before you reach it.
pub fn scroll_focused_into_view() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Ok(Some(el)) = doc.query_selector(".card.focused") else {
        return;
    };
    let Ok(el) = el.dyn_into::<web_sys::Element>() else {
        return;
    };

    let opts = ScrollIntoViewOptions::new();
    opts.set_behavior(ScrollBehavior::Smooth);
    opts.set_block(ScrollLogicalPosition::Nearest);
    opts.set_inline(ScrollLogicalPosition::Center);
    el.scroll_into_view_with_scroll_into_view_options(&opts);
}

/// Put the hero back in view.
///
/// The hero is not a `.card`, so focusing it matched nothing and the page
/// simply stayed where it was — you could arrow back to the top and still be
/// looking at the middle of the page.
pub fn scroll_to_top() {
    if let Some(win) = web_sys::window() {
        let opts = web_sys::ScrollToOptions::new();
        opts.set_top(0.0);
        opts.set_behavior(ScrollBehavior::Smooth);
        win.scroll_to_with_scroll_to_options(&opts);
    }
}

/// Scroll after the DOM has been updated with the new focus.
///
/// Reading the focused element in the same tick finds the *previous* one,
/// because Leptos has not applied the class change yet.
pub fn scroll_focused_into_view_next_frame() {
    if !should_scroll_for_focus() {
        return;
    }
    leptos::request_animation_frame(scroll_focused_into_view);
}
