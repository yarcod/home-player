//! Mounting the whole App.
//!
//! Every other suite exercises pure functions and individual components, so a
//! panic in `App` itself — the one thing that always runs — showed up as a
//! blank page with 242 tests still green. This mounts the real component tree
//! so that failure mode is caught here instead of in the browser.

use gloo_timers::future::TimeoutFuture;
use home_player_web::App;
use leptos::*;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Point the app at a port nothing listens on.
///
/// Without this the test depends on whether a real backend happens to be
/// running on :9600 — it passed while the backend was down and failed the
/// moment it came back. Pinning the base URL makes "backend unreachable" a
/// property of the test rather than of the machine.
fn use_dead_backend() {
    let win = web_sys::window().unwrap();
    let _ = js_sys::Reflect::set(
        &win,
        &wasm_bindgen::JsValue::from_str("__HOMEPLAYER_BACKEND__"),
        &wasm_bindgen::JsValue::from_str("http://127.0.0.1:1"),
    );
}

fn mount_container() -> web_sys::HtmlElement {
    use wasm_bindgen::JsCast;
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc
        .create_element("div")
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    container
}

#[wasm_bindgen_test]
fn app_mounts_without_panicking() {
    let container = mount_container();
    leptos::mount_to(container.clone(), || view! { <App /> });

    // A panic during setup leaves the container empty and the screen black.
    let root = container
        .query_selector("[data-testid=root]")
        .unwrap()
        .expect("App must render its root element");
    assert_eq!(root.id(), "home-player-root");
}

#[wasm_bindgen_test]
fn app_shows_a_loading_state_before_any_rows_arrive() {
    let container = mount_container();
    leptos::mount_to(container.clone(), || view! { <App /> });
    assert!(
        container.query_selector("[data-testid=boot-loading]").unwrap().is_some(),
        "an app with no rows yet must say so"
    );
}

/// The regression this file exists for.
///
/// With the backend down the app rendered an empty root: a black screen
/// indistinguishable from a crash, which sent us hunting for a UI bug that
/// did not exist. There is no backend in the test environment, so the fetch
/// genuinely fails here — exactly the condition being reproduced.
#[wasm_bindgen_test]
async fn unreachable_backend_is_explained_not_left_black() {
    home_player_web::i18n::set_language("en");
    use_dead_backend();
    let container = mount_container();
    leptos::mount_to(container.clone(), || view! { <App /> });

    // The initial fetch is spawned; give it a moment to fail.
    TimeoutFuture::new(750).await;

    let banner = container
        .query_selector("[data-testid=boot-error]")
        .unwrap()
        .expect("a failed fetch must be explained on screen");
    let text = banner.text_content().unwrap_or_default();
    assert!(
        text.contains("backend"),
        "the message should name what is unreachable, got: {text}"
    );
    assert!(
        !text.trim().is_empty(),
        "the banner must carry a message, not be an empty box"
    );
}

#[wasm_bindgen_test]
async fn the_screen_is_never_simply_empty() {
    // Whatever state we are in — loading, failed, or populated — something
    // must be on screen. This is the property that actually failed.
    use_dead_backend();
    let container = mount_container();
    leptos::mount_to(container.clone(), || view! { <App /> });
    TimeoutFuture::new(750).await;

    let root = container.query_selector("[data-testid=root]").unwrap().unwrap();
    let text = root.text_content().unwrap_or_default();
    assert!(!text.trim().is_empty(), "root rendered nothing at all");
}
