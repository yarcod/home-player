//! The small pill on home saying how the gaming PC is getting on after Back on a
//! game's page: the claim and the waking PC are kept for the next game.

use crate::launch_flow::{waking_left, waking_since};
use crate::model::LaunchSession;
use leptos::*;

/// Now, in epoch seconds.
pub fn now_s() -> f64 {
    js_sys::Date::now() / 1000.0
}

/// A tick every second for as long as the caller lives. Read it to redraw each
/// second, and take the time itself from `now_s`, so whatever else redraws in
/// between is up to date too.
pub fn clock() -> Signal<f64> {
    let (tick, set_tick) = create_signal(now_s());
    if let Ok(handle) = set_interval_with_handle(move || set_tick.set(now_s()), std::time::Duration::from_secs(1)) {
        on_cleanup(move || handle.clear());
    }
    Signal::derive(move || {
        tick.track();
        now_s()
    })
}

/// The pill's words: "Gaming PC waking · 41 s", "Gaming PC ready", or what
/// holds the GPU up for a prepare. None when no
/// claim is being kept, or the backend has let it go.
pub fn pill_text(session: Option<&LaunchSession>, now_s: f64, waking_since_s: Option<f64>) -> Option<String> {
    let session = session?;
    let release_at = session.release_at?;
    if now_s >= release_at {
        return None;
    }
    match session.phase.as_str() {
        "waking_vm" => Some(format!("Gaming PC waking · {} s", waking_left(now_s, waking_since_s))),
        "allocating" | "starting_stream" => Some("Gaming PC waking".to_string()),
        "reconfiguring_gpu" => Some("Gaming PC resizing its graphics share".to_string()),
        "ready" => Some("Gaming PC ready".to_string()),
        // Only a prepare gets here (Back on a page cancels a prompt): something
        // that outranks a game holds the GPU. Say so, naming it, rather than
        // wait without a word; the claim takes the GPU if it frees in time.
        "pending_confirmation" if session.blocked_by.is_empty() => Some("Gaming PC waiting · GPU busy".to_string()),
        "pending_confirmation" => Some(format!("Gaming PC waiting · GPU busy with {}", session.blocked_by.join(", "))),
        _ => None,
    }
}

/// Whether the pill is up for this session right now.
pub fn pill_shown(session: Option<&LaunchSession>, now_s: f64, waking_since_s: Option<f64>) -> bool {
    session.is_some_and(|s| s.release_at.is_some()) && pill_text(session, now_s, waking_since_s).is_some()
}

/// Only for a session kept after Back (it carries `release_at`). Takes no focus.
#[component]
pub fn PcPill(session: Signal<Option<LaunchSession>>) -> impl IntoView {
    let now = clock();
    move || {
        // The clock only matters while a claim is being kept.
        let s = session.get().filter(|s| s.release_at.is_some())?;
        pill_text(Some(&s), now.get(), waking_since())
            .map(|text| view! { <div class="pc-pill" data-testid="pc-pill" aria-live="polite">{text}</div> })
    }
}
