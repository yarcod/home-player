//! Refreshing when attention returns to the device.

use home_player_web::freshness::{
    should_refresh_on_input, IdleTracker, IDLE_THRESHOLD_MS,
};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn a_long_idle_earns_a_refresh() {
    assert!(should_refresh_on_input(700_000.0, IDLE_THRESHOLD_MS));
}

#[wasm_bindgen_test]
fn ordinary_use_does_not_refresh() {
    // An active session must not hit the backend on every keypress.
    for idle in [0.0, 100.0, 5_000.0, 599_000.0] {
        assert!(
            !should_refresh_on_input(idle, IDLE_THRESHOLD_MS),
            "idle {idle}ms must not refresh"
        );
    }
}

#[wasm_bindgen_test]
fn exactly_at_the_threshold_refreshes() {
    assert!(should_refresh_on_input(IDLE_THRESHOLD_MS, IDLE_THRESHOLD_MS));
}

#[wasm_bindgen_test]
fn the_threshold_is_ten_minutes() {
    assert_eq!(IDLE_THRESHOLD_MS, 600_000.0);
}

#[wasm_bindgen_test]
fn a_fresh_tracker_does_not_refresh_immediately() {
    // Mounting the app is not "coming back to it".
    assert!(!IdleTracker::new().note_input());
}

#[wasm_bindgen_test]
fn input_resets_the_idle_timer() {
    // Two inputs in quick succession: neither counts as returning attention.
    let tracker = IdleTracker::new();
    assert!(!tracker.note_input());
    assert!(!tracker.note_input());
}
