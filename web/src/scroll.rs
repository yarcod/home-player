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

/// Where the side rail ends when closed, in rem. The left zone starts here: pointing
/// at the rail means wanting the rail, not a row sliding along behind it.
pub const RAIL_RIGHT_REM: f64 = 12.4;
/// How far from the top and bottom the page starts scrolling, in rem. An air mouse
/// has no wheel, so without this a pointer has no way down the page.
pub const VERTICAL_ZONE_REM: f64 = 9.0;
/// Pixels per frame at full speed. Far below the sideways speed, as this moves whole
/// rows past the pointer, each of which it may be about to point at.
pub const MAX_VERTICAL_SPEED_PX: f64 = 16.0;

/// What 1rem is on a screen `width` wide. The whole layout scales with the TV.
pub fn rem(width: f64) -> f64 {
    width / 192.0
}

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

/// [`edge_scroll_speed`] for an area starting at `left`. Left of that, nothing moves.
pub fn edge_scroll_speed_beside(x: f64, width: f64, left: f64) -> f64 {
    if x < left {
        return 0.0;
    }
    edge_scroll_speed(x - left, width - left)
}

/// Pixels to scroll the page this frame for a pointer at `y`. Negative is up.
pub fn vertical_scroll_speed(y: f64, height: f64, width: f64) -> f64 {
    let zone = VERTICAL_ZONE_REM * rem(width);
    if zone <= 0.0 {
        return 0.0;
    }
    if y < zone {
        -((zone - y) / zone).powi(2) * MAX_VERTICAL_SPEED_PX
    } else if y > height - zone {
        ((y - height + zone) / zone).powi(2) * MAX_VERTICAL_SPEED_PX
    } else {
        0.0
    }
}

thread_local! {
    /// The remote is in charge: the pointer is hidden and ignored until it moves.
    static KEY_MODE: Cell<bool> = const { Cell::new(false) };
    /// Where the pointer was when it last moved focus; `None` when focus was
    /// last moved by a key.
    static POINTER_X: Cell<Option<i32>> = const { Cell::new(None) };
    /// The next focus scroll goes straight to the top of the view.
    static JUMP_PENDING: Cell<bool> = const { Cell::new(false) };
    /// When the view last jumped, in ms since the epoch.
    static JUMPED_AT: Cell<f64> = const { Cell::new(f64::NEG_INFINITY) };
}

/// How long after a jump the pointer's hovers are distrusted.
const JUMP_SETTLE_MS: f64 = 400.0;

fn set_key_mode(on: bool) {
    KEY_MODE.with(|k| k.set(on));
    if let Some(body) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.body()) {
        let _ = body.class_list().toggle_with_force("keys", on);
    }
}

/// A remote key was pressed: hide the pointer until it next moves, so that a row
/// sliding under a parked pointer can't take focus off what the remote just chose.
pub fn enter_key_mode() {
    set_key_mode(true);
}

/// Focus moved because the pointer entered a card, at this x position.
pub fn note_pointer_focus(x: i32) {
    POINTER_X.with(|p| p.set(Some(x)));
}

/// Focus moved because of a key or remote press.
pub fn note_key_focus() {
    POINTER_X.with(|p| p.set(None));
}

/// Focus is about to jump to a far-off card.
///
/// Whoever chose the destination, it has to come into view, and it goes to the
/// top rather than the nearest edge: going down, "nearest" would leave the
/// letter just chosen on the bottom row with everything after it off screen. It
/// also goes at once, because animating past hundreds of cards shows nothing
/// and would hover every card that crossed a parked pointer.
pub fn note_jump_focus() {
    note_key_focus();
    JUMP_PENDING.with(|j| j.set(true));
    JUMPED_AT.with(|t| t.set(js_sys::Date::now()));
}

/// False while a hover is more likely the view moving under a parked pointer
/// than anyone moving it. Browsers report both alike. Without this, jumping by
/// remote with an air mouse resting on the list took focus straight back off
/// the letter chosen.
pub fn hover_is_genuine() -> bool {
    js_sys::Date::now() - JUMPED_AT.with(|t| t.get()) > JUMP_SETTLE_MS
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
pub fn scroll_focused_into_view() {
    let jump = JUMP_PENDING.with(|j| j.replace(false));
    let Some(el) = focused_card() else {
        return;
    };

    let opts = ScrollIntoViewOptions::new();
    if jump {
        // The settling starts now, not when the jump was asked for: rendering a
        // whole page of cards can take up the entire allowance by itself.
        JUMPED_AT.with(|t| t.set(js_sys::Date::now()));
        opts.set_behavior(ScrollBehavior::Instant);
        opts.set_block(ScrollLogicalPosition::Start);
        opts.set_inline(ScrollLogicalPosition::Nearest);
    } else {
        opts.set_behavior(ScrollBehavior::Smooth);
        // Centred both ways: the row being worked on sits mid-screen with the rows
        // around it in view, and the next card along is already visible.
        opts.set_block(ScrollLogicalPosition::Center);
        opts.set_inline(ScrollLogicalPosition::Center);
    }
    el.scroll_into_view_with_scroll_into_view_options(&opts);
}

/// The card focus is on. The library opens over the homescreen, which keeps its
/// own focused card and comes first in the page, so the library's is looked for
/// first: otherwise the library never scrolled, and the homescreen behind did.
pub fn focused_card() -> Option<web_sys::Element> {
    let doc = web_sys::window()?.document()?;
    doc.query_selector(".browse-grid .card.focused")
        .ok()
        .flatten()
        .or_else(|| doc.query_selector(".card.focused").ok().flatten())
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

/// Go straight to the top of a page that has just changed under the viewer.
pub fn jump_to_top() {
    if let Some(win) = web_sys::window() {
        win.scroll_to_with_x_and_y(0.0, 0.0);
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
///
/// A control marked `data-no-edge-scroll` sits in the zone but is there to be
/// pointed at, so a pointer on it scrolls nothing. It is checked at the true
/// pointer position, as the nudged probe lands on whatever is beside it.
pub fn track_at(x: f64, y: f64) -> Option<web_sys::Element> {
    let doc = web_sys::window()?.document()?;
    let under_pointer = doc.element_from_point(x as f32, y as f32);
    if under_pointer.is_some_and(|el| {
        el.closest("[data-no-edge-scroll]").ok().flatten().is_some()
    }) {
        return None;
    }
    let width = web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let probe_x = x.clamp(width * 0.25, width * 0.75).max(0.0);
    let el = doc.element_from_point(probe_x as f32, y as f32)?;
    el.closest(".row-track, .browse-chips").ok().flatten()
}

/// What the page's vertical scroll zones should move for a pointer at this point:
/// a list with its own scrolling, the page, or `None` where nothing should move.
enum VerticalTarget {
    Element(web_sys::Element),
    Page,
}

fn vertical_target_at(x: f64, y: f64) -> Option<VerticalTarget> {
    let doc = web_sys::window()?.document()?;
    let el = doc.element_from_point(x as f32, y as f32)?;
    if let Some(list) = el.closest(".browse-grid, .series-episodes").ok().flatten() {
        return Some(VerticalTarget::Element(list));
    }
    let on_a_layer = el
        .closest("[data-no-edge-scroll], .browse-screen, .series-screen, .overlay-scrim, .player-scrim, .launch-overlay")
        .ok()
        .flatten();
    on_a_layer.is_none().then_some(VerticalTarget::Page)
}

fn edge_step() {
    let Some((x, y)) = POINTER_AT.with(|p| p.get()) else {
        EDGE_LOOP_RUNNING.with(|r| r.set(false));
        return;
    };
    if KEY_MODE.with(|k| k.get()) {
        EDGE_LOOP_RUNNING.with(|r| r.set(false));
        return;
    }
    let Some(win) = web_sys::window() else { return };
    let measure = |v: Result<JsValue, JsValue>| v.ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    let (width, height) = (measure(win.inner_width()), measure(win.inner_height()));

    let speed = edge_scroll_speed_beside(x, width, RAIL_RIGHT_REM * rem(width));
    if speed != 0.0 {
        if let Some(track) = track_at(x, y) {
            track.set_scroll_left(track.scroll_left() + speed.round() as i32);
        }
    }

    let down = vertical_scroll_speed(y, height, width);
    if down != 0.0 {
        match vertical_target_at(x, y) {
            Some(VerticalTarget::Element(list)) => {
                list.set_scroll_top(list.scroll_top() + down.round() as i32)
            }
            Some(VerticalTarget::Page) => win.scroll_by_with_x_and_y(0.0, down.round()),
            None => {}
        }
    }

    if speed == 0.0 && down == 0.0 {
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
        let at = (ev.client_x() as f64, ev.client_y() as f64);
        // Browsers replay a mousemove at the same spot after a scroll or a layout.
        // That isn't anyone picking up the pointer, so it can't end key mode.
        if POINTER_AT.with(|p| p.replace(Some(at))) == Some(at) {
            return;
        }
        set_key_mode(false);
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
