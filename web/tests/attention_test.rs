//! Motion holds while nobody can see the page.

use home_player_web::attention::is_away;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn a_visible_focused_page_is_watched() {
    assert!(!is_away(true, true));
}

#[wasm_bindgen_test]
fn a_hidden_page_is_away() {
    assert!(is_away(false, true));
    assert!(is_away(false, false));
}

/// A game or an Android app in front takes the focus while the kiosk stays mapped.
#[wasm_bindgen_test]
fn another_window_in_front_is_away() {
    assert!(is_away(true, false));
}
