use home_player_web::components::player_view::PlayerView;
use leptos::Callback;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use std::rc::Rc;
use std::cell::Cell;

wasm_bindgen_test_configure!(run_in_browser);

fn mount_container() -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc
        .create_element("div")
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    container
}

fn remove_container(container: &web_sys::HtmlElement) {
    let doc = web_sys::window().unwrap().document().unwrap();
    doc.body().unwrap().remove_child(container).unwrap();
}

/// PlayerView renders the scrim div with data-testid="player".
#[wasm_bindgen_test]
fn dom_player_view_renders_root() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });

    let root = container
        .query_selector("[data-testid='player']")
        .unwrap()
        .expect("[data-testid='player'] must be present");

    let cls = root.get_attribute("class").unwrap_or_default();
    assert!(
        cls.split_whitespace().any(|c| c == "player-scrim"),
        "player root must have class 'player-scrim', got: {cls:?}"
    );

    remove_container(&container);
}

/// PlayerView renders a <video> element with class player-video.
#[wasm_bindgen_test]
fn dom_player_view_renders_video_element() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });

    let video = container
        .query_selector("video.player-video")
        .unwrap()
        .expect("video.player-video must be present");

    // video element should exist with expected class
    let cls = video.get_attribute("class").unwrap_or_default();
    assert!(
        cls.split_whitespace().any(|c| c == "player-video"),
        "video must have class 'player-video', got: {cls:?}"
    );

    remove_container(&container);
}

/// PlayerView renders the close button with data-testid="player-close".
#[wasm_bindgen_test]
fn dom_player_view_renders_close_button() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });

    let btn = container
        .query_selector("[data-testid='player-close']")
        .unwrap()
        .expect("[data-testid='player-close'] must be present");

    assert_eq!(btn.text_content().unwrap_or_default(), "Close");

    remove_container(&container);
}

/// PlayerView fires the on_close callback when the close button is clicked.
#[wasm_bindgen_test]
fn dom_player_view_close_callback_fires() {
    let container = mount_container();
    let close_fired = Rc::new(Cell::new(false));
    let close_fired_clone = close_fired.clone();

    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(move |_| { close_fired_clone.set(true); }) />
        }
    });

    let close_btn = container
        .query_selector("[data-testid='player-close']")
        .unwrap()
        .expect("[data-testid='player-close'] must be present");

    let html_elem = close_btn
        .dyn_into::<web_sys::HtmlElement>()
        .expect("close button must be an HtmlElement");

    html_elem.click();

    assert!(
        close_fired.get(),
        "on_close callback must fire when Close button is clicked"
    );

    remove_container(&container);
}

/// The spinner is visible from mount until playback actually starts —
/// negotiation and buffering must not look like a dead black screen.
#[wasm_bindgen_test]
fn dom_player_view_shows_spinner_while_loading() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });
    assert!(
        container.query_selector("[data-testid='player-spinner']").unwrap().is_some(),
        "spinner must show while nothing is playing yet"
    );
    remove_container(&container);
}

/// No subtitle button when the stream has no subtitle tracks.
#[wasm_bindgen_test]
fn dom_player_view_hides_subtitle_button_without_tracks() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });
    assert!(
        container.query_selector("[data-testid='player-subtitles']").unwrap().is_none(),
        "subtitle button must be hidden when there are no tracks"
    );
    remove_container(&container);
}

/// No audio button when the stream has no (or only one) audio track.
#[wasm_bindgen_test]
fn dom_player_view_hides_audio_button_without_switchable_tracks() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });
    assert!(
        container.query_selector("[data-testid='player-audio']").unwrap().is_none(),
        "audio button must be hidden when there is nothing to switch to"
    );
    remove_container(&container);
}

/// Negotiation failure must surface a visible error, not just a console log.
#[wasm_bindgen_test]
async fn dom_player_view_negotiation_failure_shows_error() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="/play/jellyfin/abc".to_string()
                base="http://127.0.0.1:9".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });

    // The failing fetch resolves asynchronously; poll for the error node.
    let mut error = None;
    for _ in 0..50 {
        let tick = js_sys::Promise::new(&mut |resolve, _| {
            web_sys::window().unwrap()
                .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 100)
                .unwrap();
        });
        wasm_bindgen_futures::JsFuture::from(tick).await.unwrap();
        error = container.query_selector("[data-testid='player-error']").unwrap();
        if error.is_some() {
            break;
        }
    }
    let error = error.expect("negotiation failure must render [data-testid='player-error']");
    assert!(
        error.text_content().unwrap_or_default().contains("Playback failed"),
        "error node must carry a human-readable message"
    );
    // The spinner must not keep spinning over the error message.
    assert!(container.query_selector("[data-testid='player-spinner']").unwrap().is_none());
    remove_container(&container);
}

/// A relative stream URL (as the backend emits) must be resolved against the
/// backend base before it reaches the <video> element.
#[wasm_bindgen_test]
async fn dom_player_view_resolves_relative_url_against_base() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="/stream/jellyfin/Videos/x/file.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });

    // attach_source runs in create_effect after mount — wait one macrotask.
    let tick = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window().unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0)
            .unwrap();
    });
    wasm_bindgen_futures::JsFuture::from(tick).await.unwrap();

    let video = container
        .query_selector("video.player-video")
        .unwrap()
        .expect("video must be present")
        .dyn_into::<web_sys::HtmlMediaElement>()
        .unwrap();

    assert_eq!(video.src(), "http://127.0.0.1:9600/stream/jellyfin/Videos/x/file.mp4");
    remove_container(&container);
}
