use gloo_timers::future::TimeoutFuture;
use home_player_web::components::player_capsule::PlayerCapsule;
use home_player_web::components::player_view::PlayerView;
use home_player_web::dom_nav;
use home_player_web::nav::Direction;
use home_player_web::player_keys::CONTROLS_SCOPE;
use leptos::{Callback, Signal};
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn mount_container() -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    container
}

fn text(container: &web_sys::HtmlElement, selector: &str) -> String {
    container
        .query_selector(selector)
        .unwrap()
        .unwrap_or_else(|| panic!("{selector} must be present"))
        .text_content()
        .unwrap_or_default()
}

fn has(container: &web_sys::HtmlElement, selector: &str) -> bool {
    container.query_selector(selector).unwrap().is_some()
}

fn mount_capsule(
    title: Option<&str>,
    position: f64,
    duration: f64,
    show_tracks: bool,
    on_seek_to: Callback<f64>,
) -> web_sys::HtmlElement {
    let container = mount_container();
    let title = title.map(String::from);
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerCapsule
                title=Signal::derive(move || title.clone())
                subtitle=Signal::derive(|| None)
                position=Signal::derive(move || position)
                duration=Signal::derive(move || duration)
                buffered=Signal::derive(move || position)
                paused=Signal::derive(|| false)
                show_tracks=Signal::derive(move || show_tracks)
                on_toggle=Callback::new(|_| {})
                on_seek_to=on_seek_to
                on_tracks=Callback::new(|_| {})
                on_hover=Callback::new(|_| {}) />
        }
    });
    container
}

#[wasm_bindgen_test]
fn capsule_shows_times_and_title() {
    home_player_web::i18n::init("http://127.0.0.1:1");
    home_player_web::i18n::set_language("en");
    let c = mount_capsule(Some("Fellowship"), 5560.0, 10691.0, true, Callback::new(|_| {}));
    assert!(has(&c, "[data-testid='player-capsule'].player-capsule"));
    assert_eq!(text(&c, ".capsule-elapsed"), "1:32:40");
    assert_eq!(text(&c, ".capsule-remaining"), "\u{2212}1:25:31");
    assert_eq!(text(&c, ".capsule-title"), "Fellowship");
    let ends = text(&c, ".capsule-ends");
    assert!(ends.starts_with("ends "), "end time reads 'ends HH:MM', got {ends:?}");
    assert_eq!(text(&c, "[data-testid='player-tracks']").trim(), "Audio & subtitles");
    let play = c.query_selector("button.capsule-play").unwrap().expect("play button");
    assert_eq!(play.get_attribute("aria-label").as_deref(), Some("Pause"), "playing → the button pauses");
    home_player_web::i18n::set_language("sv");
    assert!(text(&c, ".capsule-ends").starts_with("slutar "));
    assert_eq!(text(&c, "[data-testid='player-tracks']").trim(), "Ljud & text");
    home_player_web::i18n::set_language("en");
    c.remove();
}

#[wasm_bindgen_test]
fn capsule_without_tracks_has_no_tracks_button_but_play_is_focusable() {
    let c = mount_capsule(None, 10.0, 100.0, false, Callback::new(|_| {}));
    assert!(!has(&c, "[data-testid='player-tracks']"));
    dom_nav::enter(CONTROLS_SCOPE, "player-controls");
    let active = web_sys::window().unwrap().document().unwrap().active_element().unwrap();
    assert!(active.class_list().contains("capsule-play"), "Up must land on play/pause");
    // With no title the row still carries the end time.
    assert!(has(&c, ".capsule-ends"));
    c.remove();
}

#[wasm_bindgen_test]
fn capsule_unknown_duration_shows_no_numbers() {
    let c = mount_capsule(Some("Film"), 0.0, f64::NAN, true, Callback::new(|_| {}));
    assert_eq!(text(&c, ".capsule-remaining"), "");
    assert_eq!(text(&c, ".capsule-ends"), "");
    let all = text(&c, ".player-capsule");
    assert!(!all.contains("NaN"), "no NaN in {all:?}");
    assert!(!all.contains('\u{2212}'), "no −0:00 in {all:?}");
    c.remove();
}

#[wasm_bindgen_test]
fn capsule_bar_click_seeks() {
    let to = Rc::new(Cell::new(-1.0));
    let sink = to.clone();
    let c = mount_capsule(Some("Film"), 0.0, 1000.0, false, Callback::new(move |s| sink.set(s)));
    let bar = c.query_selector(".capsule-bar").unwrap().expect("bar");
    let rect = bar.get_bounding_client_rect();
    assert!(rect.width() > 0.0);
    js_sys::Reflect::set(&js_sys::global(), &"__bar".into(), &bar).unwrap();
    js_sys::eval(&format!(
        "window.__bar.dispatchEvent(new MouseEvent('click', {{bubbles: true, clientX: {}, clientY: {}}})); delete window.__bar;",
        rect.left() + rect.width() / 2.0,
        rect.top() + rect.height() / 2.0,
    ))
    .unwrap();
    assert!((to.get() - 500.0).abs() <= 20.0, "seeked to {}", to.get());
    c.remove();
}

fn mount_player(keys: leptos::RwSignal<(u32, Direction)>) -> web_sys::HtmlElement {
    let c = mount_container();
    leptos::mount_to(c.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://127.0.0.1:9600".to_string() keys
                title=Signal::derive(|| Some("Fellowship".to_string()))
                on_close=Callback::new(|_| {}) />
        }
    });
    c
}

#[wasm_bindgen_test]
async fn player_view_has_no_native_controls() {
    let keys = leptos::create_rw_signal((0u32, Direction::Back));
    let c = mount_player(keys);
    TimeoutFuture::new(10).await;
    let video = c.query_selector("video.player-video").unwrap().expect("video");
    assert!(!video.has_attribute("controls"), "the capsule replaces WebKit's controls");
    assert!(has(&c, "[data-testid='player-capsule']"));
    assert_eq!(text(&c, ".capsule-title"), "Fellowship");
    assert!(!has(&c, ".player-controls-top"));
    assert!(!has(&c, "[data-testid='player-close']"));
    c.remove();
}

fn press(keys: leptos::RwSignal<(u32, Direction)>, dir: Direction) {
    use leptos::SignalUpdate;
    keys.update(|(n, d)| {
        *n += 1;
        *d = dir;
    });
}

/// A seek moves the elapsed time at once, before the video reports `seeked`.
#[wasm_bindgen_test]
async fn seek_key_moves_the_time_at_once() {
    let keys = leptos::create_rw_signal((0u32, Direction::Back));
    let c = mount_player(keys);
    TimeoutFuture::new(10).await;
    assert_eq!(text(&c, ".capsule-elapsed"), "0:00");
    press(keys, Direction::Right);
    assert_eq!(text(&c, ".capsule-elapsed"), "0:10");
    c.remove();
}

/// An air-mouse click on a capsule button must not leave focus on it: with
/// nothing focused, the next Right seeks rather than walking the buttons.
#[wasm_bindgen_test]
async fn pointer_click_leaves_no_focus_so_right_still_seeks() {
    let keys = leptos::create_rw_signal((0u32, Direction::Back));
    let c = mount_player(keys);
    TimeoutFuture::new(10).await;
    let play = c
        .query_selector("button.capsule-play")
        .unwrap()
        .expect("play")
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    // A real pointer press focuses the button on mousedown; a dispatched one
    // can't, so focus it by hand, then send the pointer's click (detail 1).
    play.focus().unwrap();
    js_sys::Reflect::set(&js_sys::global(), &"__play".into(), &play).unwrap();
    js_sys::eval(
        "window.__play.dispatchEvent(new MouseEvent('click', {bubbles: true, detail: 1})); delete window.__play;",
    )
    .unwrap();
    assert!(!dom_nav::has_focus(CONTROLS_SCOPE), "a pointer click leaves no focus in the capsule");
    press(keys, Direction::Right);
    TimeoutFuture::new(10).await;
    assert!(!dom_nav::has_focus(CONTROLS_SCOPE), "Right must seek, not walk the buttons");
    assert_eq!(text(&c, ".capsule-elapsed"), "0:10");
    let video = c
        .query_selector("video.player-video")
        .unwrap()
        .unwrap()
        .dyn_into::<web_sys::HtmlMediaElement>()
        .unwrap();
    assert_eq!(video.current_time(), 10.0, "the video moved by one seek step");
    c.remove();
}

/// The pointer resting on the capsule keeps it up past the idle delay while
/// the film plays; leaving lets it fade again.
#[wasm_bindgen_test]
async fn hovering_the_capsule_keeps_it_up() {
    use home_player_web::components::player_view::CHROME_IDLE_MS;
    // A source that fails at once, so its `error` is over before the film
    // "plays" (an error would keep the chrome up on its own).
    let c = mount_container();
    leptos::mount_to(c.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="http://127.0.0.1:1/v.mp4".to_string()
                base="http://127.0.0.1:1".to_string() on_close=Callback::new(|_| {}) />
        }
    });
    TimeoutFuture::new(300).await;
    let video = c.query_selector("video.player-video").unwrap().unwrap();
    video.dispatch_event(&web_sys::Event::new("playing").unwrap()).unwrap();
    let capsule = c.query_selector(".player-capsule").unwrap().unwrap();
    capsule.dispatch_event(&web_sys::Event::new("mouseenter").unwrap()).unwrap();
    let scrim = c.query_selector("[data-testid='player']").unwrap().unwrap();
    TimeoutFuture::new(CHROME_IDLE_MS + 300).await;
    assert!(!scrim.class_list().contains("player-idle"), "hovered capsule must not idle out");
    capsule.dispatch_event(&web_sys::Event::new("mouseleave").unwrap()).unwrap();
    TimeoutFuture::new(CHROME_IDLE_MS + 300).await;
    assert!(scrim.class_list().contains("player-idle"), "after leaving, it idles out as usual");
    c.remove();
}

fn mount_strip(strip: bool, label: Option<&str>) -> web_sys::HtmlElement {
    let container = mount_container();
    let label = label.map(String::from);
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerCapsule
                title=Signal::derive(|| None)
                subtitle=Signal::derive(|| None)
                position=Signal::derive(|| 30.0)
                duration=Signal::derive(|| 100.0)
                buffered=Signal::derive(|| 30.0)
                paused=Signal::derive(|| false)
                show_tracks=Signal::derive(|| true)
                on_toggle=Callback::new(|_| {})
                on_seek_to=Callback::new(|_| {})
                on_tracks=Callback::new(|_| {})
                on_hover=Callback::new(|_| {})
                strip=Signal::derive(move || strip)
                seek_label=Signal::derive(move || label.clone()) />
        }
    });
    container
}

/// After a seek from a clean screen the capsule is a slim strip with the
/// accumulated change over the head; otherwise neither.
#[wasm_bindgen_test]
fn capsule_strip_mode_and_delta_label() {
    let c = mount_strip(true, Some("+30 s"));
    let root = c.query_selector(".player-capsule").unwrap().unwrap();
    assert!(root.class_list().contains("capsule-strip"));
    assert_eq!(text(&c, ".capsule-delta"), "+30 s");
    c.remove();
    let c = mount_capsule(None, 30.0, 100.0, true, Callback::new(|_| {}));
    let root = c.query_selector(".player-capsule").unwrap().unwrap();
    assert!(!root.class_list().contains("capsule-strip"));
    assert!(!has(&c, ".capsule-delta"));
    c.remove();
}

/// The progress bar takes focus from the remote (Down), but stepping between
/// the buttons passes over it.
#[wasm_bindgen_test]
fn the_bar_is_focusable_but_not_a_button_stop() {
    let c = mount_capsule(None, 30.0, 100.0, true, Callback::new(|_| {}));
    let bar = c.query_selector(".capsule-bar").unwrap().unwrap();
    assert_eq!(bar.get_attribute("tabindex").as_deref(), Some("-1"));
    assert!(!bar.has_attribute("data-nav"));
    dom_nav::enter_at(CONTROLS_SCOPE, ".capsule-play");
    dom_nav::step(CONTROLS_SCOPE, Direction::Right);
    let active = web_sys::window().unwrap().document().unwrap().active_element().unwrap();
    assert!(active.class_list().contains("capsule-tracks"), "Right from play goes to Ljud & text");
    c.remove();
}

/// An air-mouse click on the bar seeks and leaves no focus on it, so the next
/// Left/Right is not taken as the bar's.
#[wasm_bindgen_test]
fn pointer_click_on_the_bar_leaves_no_focus() {
    let c = mount_capsule(None, 30.0, 100.0, true, Callback::new(|_| {}));
    let bar = c
        .query_selector(".capsule-bar")
        .unwrap()
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    bar.focus().unwrap();
    js_sys::Reflect::set(&js_sys::global(), &"__bar".into(), &bar).unwrap();
    js_sys::eval("window.__bar.dispatchEvent(new MouseEvent('click', {bubbles: true, detail: 1})); delete window.__bar;").unwrap();
    let active = web_sys::window().unwrap().document().unwrap().active_element();
    assert!(!active.map(|a| a.class_list().contains("capsule-bar")).unwrap_or(false), "the click left focus on the bar");
    c.remove();
}
