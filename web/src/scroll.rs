//! Keep the focused card on screen.
//!
//! Spatial navigation moves an index, not the viewport, so focus could walk
//! off the bottom of the page or past the end of a row and carry on moving
//! invisibly. Nothing in the DOM scrolls on its own here: rows scroll
//! horizontally inside their own track and the page scrolls vertically, so the
//! focused element has to ask for both.

use std::cell::Cell;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{ScrollBehavior, ScrollIntoViewOptions, ScrollLogicalPosition};

/// Where edge scrolling begins, as a fraction of viewport width.
pub const EDGE_OUTER: f64 = 0.20;
/// Where it reaches full speed. Between the two the speed ramps, so dwelling
/// just inside the zone nudges the row and pushing to the rim moves fast —
/// the control a single on/off threshold cannot give.
pub const EDGE_INNER: f64 = 0.08;
/// Pixels per frame at full speed (~4700px/s at 60fps) — about fifteen cards
/// a second, so a long row crosses in roughly the time it takes to decide you
/// want to cross it.
pub const MAX_EDGE_SPEED_PX: f64 = 78.0;

/// Kept for the focus rule below.
pub const EDGE_FRACTION: f64 = EDGE_OUTER;

fn ramp(fraction_from_edge: f64) -> f64 {
    let linear = if fraction_from_edge >= EDGE_OUTER {
        0.0
    } else if fraction_from_edge <= EDGE_INNER {
        1.0
    } else {
        (EDGE_OUTER - fraction_from_edge) / (EDGE_OUTER - EDGE_INNER)
    };
    // Squared, so the top speed can be high without the whole zone feeling
    // twitchy: the outer half of the ramp stays gentle and the last stretch
    // accelerates hard.
    linear * linear
}

/// Pixels to scroll this frame for a pointer at `x` in a viewport `width`
/// wide. Negative scrolls left, positive right, zero means outside the zone.
pub fn edge_scroll_speed(x: f64, width: f64) -> f64 {
    if width <= 0.0 {
        return 0.0;
    }
    let left = ramp(x / width);
    if left > 0.0 {
        return -left * MAX_EDGE_SPEED_PX;
    }
    let right = ramp((width - x) / width);
    if right > 0.0 {
        return right * MAX_EDGE_SPEED_PX;
    }
    0.0
}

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
/// cannot see where it went. A hover never does. Pointer scrolling is handled
/// separately and continuously by [`install_edge_scroll`] — snapping the
/// hovered card to centre moved it out from under the cursor, and because
/// that brought the next card under the pointer it re-triggered immediately,
/// which is what made it run away.
pub fn should_scroll_for_focus() -> bool {
    POINTER_X.with(|p| p.get()).is_none()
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

thread_local! {
    /// Latest pointer position, or `None` once it has left the window.
    static POINTER_AT: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
    static EDGE_LOOP_RUNNING: Cell<bool> = const { Cell::new(false) };
}

/// The horizontally scrollable track under a point, if any.
///
/// Probing is nudged inwards from the true pointer x: at the very edge of the
/// window the point can land outside any row, so the innermost — and fastest
/// — part of the zone would find nothing to scroll and silently stop.
fn track_at(x: f64, y: f64) -> Option<web_sys::Element> {
    let doc = web_sys::window()?.document()?;
    let width = web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let probe_x = x.clamp(width * 0.25, width * 0.75).max(0.0);
    let el = doc.element_from_point(probe_x as f32, y as f32)?;
    el.closest(".row-track, .browse-grid").ok().flatten()
}

fn edge_step() {
    let Some((x, y)) = POINTER_AT.with(|p| p.get()) else {
        EDGE_LOOP_RUNNING.with(|r| r.set(false));
        return;
    };
    let width = web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);

    let speed = edge_scroll_speed(x, width);
    if speed != 0.0 {
        if let Some(track) = track_at(x, y) {
            track.set_scroll_left(track.scroll_left() + speed.round() as i32);
        }
    }

    if speed == 0.0 {
        // Idle out rather than burning a frame callback forever; the next
        // mousemove restarts the loop.
        EDGE_LOOP_RUNNING.with(|r| r.set(false));
        return;
    }
    leptos::request_animation_frame(edge_step);
}

fn ensure_edge_loop() {
    if EDGE_LOOP_RUNNING.with(|r| r.get()) {
        return;
    }
    EDGE_LOOP_RUNNING.with(|r| r.set(true));
    leptos::request_animation_frame(edge_step);
}

/// Scroll rows continuously while the pointer rests near a screen edge.
///
/// Driven by pointer *position* rather than by which card is hovered: the
/// row moves by pixels, at a speed set by how deep into the zone you are, so
/// it never depends on a new card arriving under the cursor to keep going.
/// That dependency is what made the old behaviour run away in one direction
/// and stall in the other.
pub fn install_edge_scroll() {
    let Some(win) = web_sys::window() else { return };

    let on_move = Closure::<dyn Fn(web_sys::MouseEvent)>::new(move |ev: web_sys::MouseEvent| {
        POINTER_AT.with(|p| p.set(Some((ev.client_x() as f64, ev.client_y() as f64))));
        ensure_edge_loop();
    });
    let _ = win.add_event_listener_with_callback("mousemove", on_move.as_ref().unchecked_ref());
    on_move.forget();

    // Leaving the window must stop the scroll, or it keeps running against a
    // pointer position that no longer exists.
    //
    // `mouseout` BUBBLES, so it fires every time the pointer crosses from one
    // element to another — which cancelled the scroll constantly. It only went
    // unnoticed away from the edges because the next mousemove restarted it;
    // resting against the rim produces no mousemove, so there scrolling simply
    // died. A null relatedTarget is what actually means "left the window".
    let on_out = Closure::<dyn Fn(web_sys::MouseEvent)>::new(move |ev: web_sys::MouseEvent| {
        if ev.related_target().is_none() {
            POINTER_AT.with(|p| p.set(None));
        }
    });
    let _ = win.add_event_listener_with_callback("mouseout", on_out.as_ref().unchecked_ref());
    on_out.forget();
}
