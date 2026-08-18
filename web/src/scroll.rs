//! Keep the focused card on screen.
//!
//! Spatial navigation moves an index, not the viewport, so focus could walk
//! off the bottom of the page or past the end of a row and carry on moving
//! invisibly. Nothing in the DOM scrolls on its own here: rows scroll
//! horizontally inside their own track and the page scrolls vertically, so the
//! focused element has to ask for both.

use wasm_bindgen::JsCast;
use web_sys::{ScrollBehavior, ScrollIntoViewOptions, ScrollLogicalPosition};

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
    leptos::request_animation_frame(scroll_focused_into_view);
}
