use home_player_web::components::player_view::PlayerView;
use leptos::{Callback, SignalSet};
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

/// There is no Close button: Back closes. The capsule is the only chrome.
#[wasm_bindgen_test]
fn dom_player_view_has_capsule_and_no_close_button() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });
    assert!(container.query_selector("[data-testid='player-capsule']").unwrap().is_some());
    assert!(container.query_selector("[data-testid='player-close']").unwrap().is_none());
    remove_container(&container);
}

/// The capsule's play button drives the video and is labelled for what it does.
#[wasm_bindgen_test]
fn dom_player_view_capsule_play_button_toggles() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });
    let video = video_of(&container);
    let played = Rc::new(Cell::new(false));
    let p = played.clone();
    let spy = wasm_bindgen::closure::Closure::<dyn FnMut() -> js_sys::Promise>::new(move || {
        p.set(true);
        js_sys::Promise::resolve(&wasm_bindgen::JsValue::UNDEFINED)
    });
    js_sys::Reflect::set(&video, &"play".into(), spy.as_ref()).unwrap();
    let play = container
        .query_selector("button.capsule-play")
        .unwrap()
        .expect("capsule play button")
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    assert_eq!(play.get_attribute("aria-label").as_deref(), Some("Play"), "paused at mount");
    play.click();
    assert!(played.get(), "the play button must start a paused film");
    fire(&video, "play");
    assert_eq!(play.get_attribute("aria-label").as_deref(), Some("Pause"));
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

/// No "Ljud & text" pill when there is nothing to choose.
#[wasm_bindgen_test]
fn dom_player_view_hides_tracks_button_without_tracks() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {}) />
        }
    });
    assert!(
        container.query_selector("[data-testid='player-tracks']").unwrap().is_none(),
        "the tracks pill must be hidden when there is nothing to switch"
    );
    remove_container(&container);
}

/// Negotiation failure must surface a visible error, not just a console log.
#[wasm_bindgen_test]
async fn dom_player_view_negotiation_failure_shows_error() {
    home_player_web::i18n::set_language("en");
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
    home_player_web::i18n::set_language("sv");
    assert!(error.text_content().unwrap_or_default().contains("Uppspelningen misslyckades"));
    home_player_web::i18n::set_language("en");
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

fn mount_with(held: leptos::RwSignal<bool>, on_ready: Callback<()>) -> web_sys::HtmlElement {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {})
                held=leptos::Signal::from(held)
                on_ready=on_ready />
        }
    });
    container
}

fn video_of(container: &web_sys::HtmlElement) -> web_sys::HtmlVideoElement {
    container
        .query_selector("video.player-video")
        .unwrap()
        .expect("video must be present")
        .dyn_into::<web_sys::HtmlVideoElement>()
        .unwrap()
}

fn fire(video: &web_sys::HtmlVideoElement, name: &str) {
    video.dispatch_event(&web_sys::Event::new(name).unwrap()).unwrap();
}

/// A held player is invisible, inert and does not autoplay.
#[wasm_bindgen_test]
fn held_player_is_hidden_and_paused() {
    let held = leptos::create_rw_signal(true);
    let container = mount_with(held, Callback::new(|_| {}));
    let scrim = container.query_selector("[data-testid='player']").unwrap().unwrap();
    assert!(scrim.class_list().contains("held"), "scrim must carry 'held'");
    let video = video_of(&container);
    assert!(!video.autoplay(), "a held video must not autoplay");
    assert!(video.paused());
    held.set(false);
    assert!(!scrim.class_list().contains("held"), "'held' must drop on release");
    remove_container(&container);
}

/// canplay fires repeatedly (every seek/stall); readiness is announced once.
#[wasm_bindgen_test]
fn on_ready_fires_once_after_canplay() {
    let count = Rc::new(Cell::new(0u32));
    let c = count.clone();
    let container = mount_with(leptos::create_rw_signal(false), Callback::new(move |_| c.set(c.get() + 1)));
    let video = video_of(&container);
    assert_eq!(count.get(), 0);
    fire(&video, "canplay");
    fire(&video, "canplay");
    assert_eq!(count.get(), 1);
    remove_container(&container);
}

/// Dropping the hold starts the film.
#[wasm_bindgen_test]
async fn releasing_hold_plays() {
    let held = leptos::create_rw_signal(true);
    let container = mount_with(held, Callback::new(|_| {}));
    let video = video_of(&container);
    // Spy on play(): whether a stub source actually starts is the browser's call.
    let played = Rc::new(Cell::new(false));
    let p = played.clone();
    let spy = wasm_bindgen::closure::Closure::<dyn FnMut() -> js_sys::Promise>::new(move || {
        p.set(true);
        js_sys::Promise::resolve(&wasm_bindgen::JsValue::UNDEFINED)
    });
    js_sys::Reflect::set(&video, &"play".into(), spy.as_ref()).unwrap();
    assert!(!played.get());
    held.set(false);
    let tick = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window().unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 50)
            .unwrap();
    });
    wasm_bindgen_futures::JsFuture::from(tick).await.unwrap();
    assert!(played.get(), "releasing the hold must call play()");
    remove_container(&container);
}

/// from_start discards the saved resume point (600 s here) but not a
/// mid-film position carried across a re-negotiation.
#[wasm_bindgen_test]
fn from_start_ignores_resume() {
    use home_player_web::components::player_view::start_position;
    assert_eq!(start_position(Some(600.0), None, false), Some(600.0));
    assert_eq!(start_position(Some(600.0), None, true), None);
    assert_eq!(start_position(Some(600.0), Some(42.0), true), Some(42.0));
}

/// A held player that can't start says why, so the launch waiting on it fails
/// at once rather than at its timeout.
#[wasm_bindgen_test]
async fn dom_player_view_reports_errors() {
    let container = mount_container();
    let error = Rc::new(std::cell::RefCell::new(None::<String>));
    let sink = error.clone();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="/play/jellyfin/x".to_string()
                base="http://127.0.0.1:1".to_string()
                held=leptos::Signal::derive(|| true)
                on_error=Callback::new(move |e: String| *sink.borrow_mut() = Some(e))
                on_close=Callback::new(|_| {}) />
        }
    });
    gloo_timers::future::TimeoutFuture::new(500).await;
    assert!(error.borrow().is_some(), "a failed negotiation must be reported");
    remove_container(&container);
}

// --- Auto-hiding the player chrome ------------------------------------------

use home_player_web::components::player_view::{chrome_hidden, CHROME_IDLE_MS};

/// Playing and left alone: the buttons and the pointer get out of the film.
#[wasm_bindgen_test]
fn chrome_hides_while_playing_and_idle() {
    assert!(chrome_hidden(true, true, false, false));
}

/// Any recent input brings them back.
#[wasm_bindgen_test]
fn chrome_shows_after_input() {
    assert!(!chrome_hidden(true, false, false, false));
}

/// Paused is when you want to see Close and the track menus.
#[wasm_bindgen_test]
fn chrome_stays_while_paused() {
    assert!(!chrome_hidden(false, true, false, false));
}

/// An open subtitle or audio menu is never hidden from under the user.
#[wasm_bindgen_test]
fn chrome_stays_while_a_menu_is_open() {
    assert!(!chrome_hidden(true, true, true, false));
}

/// The spinner and the error message are not chrome to tidy away.
#[wasm_bindgen_test]
fn chrome_stays_while_loading_or_failed() {
    assert!(!chrome_hidden(true, true, false, true));
}

#[wasm_bindgen_test]
fn chrome_idle_delay_is_a_few_seconds() {
    assert!((2_000..=5_000).contains(&CHROME_IDLE_MS));
}

async fn tick() {
    let t = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window().unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 20)
            .unwrap();
    });
    wasm_bindgen_futures::JsFuture::from(t).await.unwrap();
}

fn press(keys: leptos::RwSignal<(u32, home_player_web::nav::Direction)>, dir: home_player_web::nav::Direction) {
    use leptos::SignalUpdate;
    keys.update(|(n, d)| {
        *n += 1;
        *d = dir;
    });
}

/// Back from the remote closes a film with no menu open.
#[wasm_bindgen_test]
async fn remote_back_closes_the_player() {
    use home_player_web::nav::Direction;
    let container = mount_container();
    let closed = Rc::new(Cell::new(0));
    let keys = leptos::create_rw_signal((0u32, Direction::Back));
    {
        let closed = closed.clone();
        leptos::mount_to(container.clone(), move || {
            leptos::view! {
                <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                    base="http://127.0.0.1:9600".to_string() keys
                    on_close=Callback::new(move |_| closed.set(closed.get() + 1)) />
            }
        });
    }
    tick().await;
    assert_eq!(closed.get(), 0, "mounting is no key press");
    press(keys, Direction::Back);
    tick().await;
    assert_eq!(closed.get(), 1);
    remove_container(&container);
}

/// Up puts focus on the capsule's play button; Select presses it. Back with
/// it focused drops focus only, and the next Back closes the film.
#[wasm_bindgen_test]
async fn remote_up_reaches_the_buttons() {
    use home_player_web::nav::Direction;
    let container = mount_container();
    let closed = Rc::new(Cell::new(0));
    let keys = leptos::create_rw_signal((0u32, Direction::Back));
    {
        let closed = closed.clone();
        leptos::mount_to(container.clone(), move || {
            leptos::view! {
                <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                    base="http://127.0.0.1:9600".to_string() keys
                    on_close=Callback::new(move |_| closed.set(closed.get() + 1)) />
            }
        });
    }
    let video = video_of(&container);
    let played = Rc::new(Cell::new(0));
    let p = played.clone();
    let spy = wasm_bindgen::closure::Closure::<dyn FnMut() -> js_sys::Promise>::new(move || {
        p.set(p.get() + 1);
        js_sys::Promise::resolve(&wasm_bindgen::JsValue::UNDEFINED)
    });
    js_sys::Reflect::set(&video, &"play".into(), spy.as_ref()).unwrap();
    tick().await;
    press(keys, Direction::Up);
    tick().await;
    let active = web_sys::window().unwrap().document().unwrap().active_element().unwrap();
    assert!(active.class_list().contains("capsule-play"),
        "with no tracks, play/pause is the only button");
    press(keys, Direction::Select);
    tick().await;
    assert_eq!(played.get(), 1, "Select presses play/pause");
    assert_eq!(closed.get(), 0);
    press(keys, Direction::Back);
    tick().await;
    assert_eq!(closed.get(), 0, "the first Back only drops focus");
    press(keys, Direction::Back);
    tick().await;
    assert_eq!(closed.get(), 1, "the second Back closes the film");
    remove_container(&container);
}

/// /play negotiation tells the owner the film's frame rate before it's ready,
/// and a film that plays to its end says so.
#[wasm_bindgen_test]
async fn frame_rate_comes_before_ready_and_ended_is_reported() {
    use gloo_timers::future::TimeoutFuture;
    use std::cell::RefCell;
    js_sys::eval("window.__realFetch = window.fetch").unwrap();
    js_sys::eval(
        r#"window.fetch = () => Promise.resolve(new Response(
            '{"url":"http://example.com/v.mp4","play_method":"direct","frame_rate":23.976}',
            {headers: {"Content-Type": "application/json"}}))"#,
    )
    .unwrap();
    let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let (on_rate, on_ready, on_ended) = (log.clone(), log.clone(), log.clone());
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="/play/jellyfin/abc".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {})
                on_frame_rate=Callback::new(move |fps: Option<f64>| on_rate.borrow_mut().push(format!("rate {fps:?}")))
                on_ready=Callback::new(move |_| on_ready.borrow_mut().push("ready".to_string()))
                on_ended=Callback::new(move |_| on_ended.borrow_mut().push("ended".to_string())) />
        }
    });
    let video = video_of(&container);
    TimeoutFuture::new(50).await;
    fire(&video, "canplay");
    fire(&video, "ended");
    assert_eq!(*log.borrow(), vec!["rate Some(23.976)", "ready", "ended"]);
    js_sys::eval("window.fetch = window.__realFetch; delete window.__realFetch").unwrap();
    remove_container(&container);
}

/// Held again (the launcher leaving a film under the black): it stops, so
/// its sound doesn't carry on while the TV changes mode.
#[wasm_bindgen_test]
async fn holding_a_playing_film_pauses_it() {
    use gloo_timers::future::TimeoutFuture;
    let held = leptos::create_rw_signal(false);
    let container = mount_with(held, Callback::new(|_| {}));
    let video = video_of(&container);
    // A headless browser won't start a source-less video, so watch the call.
    let spy = js_sys::Function::new_no_args("window.__pauses = (window.__pauses || 0) + 1;");
    js_sys::Reflect::set(&video, &"pause".into(), &spy).unwrap();
    js_sys::eval("window.__pauses = 0").unwrap();
    // Effects first run after mount; mounting unheld pauses nothing.
    TimeoutFuture::new(20).await;
    assert_eq!(js_sys::eval("window.__pauses").unwrap().as_f64(), Some(0.0));
    held.set(true);
    TimeoutFuture::new(20).await;
    assert_eq!(js_sys::eval("window.__pauses").unwrap().as_f64(), Some(1.0), "held means not playing");
    remove_container(&container);
}

/// Negotiation that never answers: no source, so no stray `error` keeps the
/// chrome up while a test drives the video's events by hand.
fn stall_negotiation() {
    js_sys::eval("window.__realFetch = window.fetch; window.fetch = () => new Promise(() => {})").unwrap();
}

fn unstall_negotiation() {
    js_sys::eval("window.fetch = window.__realFetch; delete window.__realFetch").unwrap();
}

/// A held film starts clean: no capsule under the black, none between the
/// release and `playing`, and none after it until someone touches something.
#[wasm_bindgen_test]
async fn held_start_never_flashes_the_capsule() {
    use gloo_timers::future::TimeoutFuture;
    stall_negotiation();
    let held = leptos::create_rw_signal(true);
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="/play/jellyfin/x".to_string()
                base="http://127.0.0.1:9600".to_string()
                on_close=Callback::new(|_| {})
                held=leptos::Signal::from(held) />
        }
    });
    let video = video_of(&container);
    let spy = js_sys::Function::new_no_args("return Promise.resolve();");
    js_sys::Reflect::set(&video, &"play".into(), &spy).unwrap();
    let scrim = container.query_selector("[data-testid='player']").unwrap().unwrap();
    TimeoutFuture::new(20).await;
    assert!(scrim.class_list().contains("player-idle"), "held: the capsule counts as hidden");
    held.set(false);
    assert!(scrim.class_list().contains("player-idle"), "released, not started: still no capsule");
    TimeoutFuture::new(50).await;
    assert!(scrim.class_list().contains("player-idle"), "loading after the release is no reason to show it");
    fire(&video, "playing");
    assert!(scrim.class_list().contains("player-idle"), "playing with no key pressed: no capsule");
    // Input still brings it up.
    let key = web_sys::KeyboardEvent::new("keydown").unwrap();
    web_sys::window().unwrap().dispatch_event(&key).unwrap();
    assert!(!scrim.class_list().contains("player-idle"), "a key brings the capsule up");
    unstall_negotiation();
    remove_container(&container);
}

/// The remote put focus on the capsule, then a pointer click on the film took
/// it away: the capsule must idle out again rather than stay up for good.
#[wasm_bindgen_test]
async fn focus_leaving_the_capsule_lets_it_idle() {
    use gloo_timers::future::TimeoutFuture;
    use home_player_web::nav::Direction;
    stall_negotiation();
    let keys = leptos::create_rw_signal((0u32, Direction::Back));
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="/play/jellyfin/x".to_string()
                base="http://127.0.0.1:9600".to_string() keys
                on_close=Callback::new(|_| {}) />
        }
    });
    let video = video_of(&container);
    TimeoutFuture::new(20).await;
    fire(&video, "playing");
    press(keys, Direction::Up);
    TimeoutFuture::new(10).await;
    let active = web_sys::window().unwrap().document().unwrap().active_element().unwrap();
    assert!(active.class_list().contains("capsule-play"));
    // What a pointer press on the (unfocusable) film does to the focus.
    active.dyn_into::<web_sys::HtmlElement>().unwrap().blur().unwrap();
    let scrim = container.query_selector("[data-testid='player']").unwrap().unwrap();
    TimeoutFuture::new(CHROME_IDLE_MS + 300).await;
    assert!(scrim.class_list().contains("player-idle"), "focus gone from the capsule: it idles out");
    unstall_negotiation();
    remove_container(&container);
}
