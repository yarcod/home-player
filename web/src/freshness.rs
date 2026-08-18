//! Ask the backend to refresh when attention comes back to the device.
//!
//! The backend polls its providers every few minutes, which is the wrong
//! granularity for "I just woke the TV": you want what you are looking at to
//! be current within a second or two of looking at it, not on the next tick.
//!
//! Three moments count as attention returning — the page becoming visible,
//! the window regaining focus, and the first input after a long idle. The
//! backend debounces, so overlapping triggers cost one poll rather than three.

use crate::api;
use leptos::*;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

/// How long a session must sit still before the next input counts as
/// "coming back" rather than ordinary use.
pub const IDLE_THRESHOLD_MS: f64 = 600_000.0; // 10 minutes

/// Whether an input after `idle_ms` of quiet should trigger a refresh.
///
/// Pure so the rule is testable without waiting ten minutes.
pub fn should_refresh_on_input(idle_ms: f64, threshold_ms: f64) -> bool {
    idle_ms >= threshold_ms
}

fn now_ms() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or(0.0)
}

/// Tracks when the session was last active, and answers whether an input now
/// counts as returning attention.
#[derive(Clone)]
pub struct IdleTracker {
    last_input_ms: Rc<Cell<f64>>,
}

impl Default for IdleTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl IdleTracker {
    pub fn new() -> Self {
        Self { last_input_ms: Rc::new(Cell::new(now_ms())) }
    }

    /// Record activity and report whether this input followed a long enough
    /// gap to be worth a refresh. The timer resets either way, so an active
    /// session never refreshes on interaction — only one that has been sitting
    /// still does.
    pub fn note_input(&self) -> bool {
        let now = now_ms();
        let idle = now - self.last_input_ms.get();
        self.last_input_ms.set(now);
        should_refresh_on_input(idle, IDLE_THRESHOLD_MS)
    }
}

fn request_refresh(base: &str) {
    let base = base.to_string();
    spawn_local(async move {
        if let Err(e) = api::refresh(&base).await {
            // Not worth surfacing: the rows are merely staler than they could
            // be, and the next poll will fix it.
            leptos::logging::warn!("refresh failed: {e}");
        }
    });
}

/// Wire the page-visibility and window-focus triggers. The idle trigger is
/// driven from the input handler via [`IdleTracker`].
pub fn install_freshness(base: String) {
    let Some(win) = web_sys::window() else { return };

    let for_visibility = base.clone();
    let visibility = Closure::<dyn Fn()>::new(move || {
        let visible = web_sys::window()
            .and_then(|w| w.document())
            .map(|d| d.visibility_state() == web_sys::VisibilityState::Visible)
            .unwrap_or(false);
        if visible {
            request_refresh(&for_visibility);
        }
    });
    if let Some(doc) = win.document() {
        let _ = doc.add_event_listener_with_callback(
            "visibilitychange",
            visibility.as_ref().unchecked_ref(),
        );
    }
    visibility.forget();

    let for_focus = base;
    let focus = Closure::<dyn Fn()>::new(move || request_refresh(&for_focus));
    let _ = win.add_event_listener_with_callback("focus", focus.as_ref().unchecked_ref());
    focus.forget();
}

/// Refresh because input arrived after a long idle.
pub fn refresh_after_idle(base: &str) {
    request_refresh(base);
}
