//! A film's refresh change is hidden inside the launch's black and the exit's,
//! and the TV always comes back to 60 Hz. Apart from `app_launch_test` because
//! these wait through real animations, and one target must stay within the
//! test runner's 20 second timeout.

use gloo_timers::future::TimeoutFuture;
use home_player_web::components::details_page::{Opening, PlayFrom};
use home_player_web::launcher::{LaunchStage, Launcher, Source};
use home_player_web::model::Item;
use home_player_web::transition::{Event, Phase};
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn install_bridge() {
    js_sys::eval(
        r#"
        window.__HOMEPLAYER_BRIDGE__ = {
            capabilities: () => [],
            launch: () => Promise.resolve(),
        };
        "#,
    )
    .unwrap();
}

fn find(container: &web_sys::HtmlElement, selector: &str) -> Option<web_sys::HtmlElement> {
    container.query_selector(selector).unwrap().and_then(|e| e.dyn_into().ok())
}

fn film() -> Item {
    serde_json::from_str(r#"{"id":"jellyfin:movie:m","title":"M","type":"movie","action":{"type":"url","value":"/play/jellyfin/m"}}"#).unwrap()
}

/// A shell whose `setRefresh` records the rate asked for and settles only when
/// the test says so, or a shell without the method at all.
fn install_refresh_bridge(can_switch: bool) {
    install_bridge();
    if can_switch {
        js_sys::eval(
            r#"
            window.__refreshCalls = [];
            window.__settles = [];
            window.__HOMEPLAYER_BRIDGE__.setRefresh = (fps) => {
                window.__refreshCalls.push(fps);
                return new Promise((resolve) => window.__settles.push(resolve));
            };
            "#,
        )
        .unwrap();
    } else {
        js_sys::eval("window.__refreshCalls = []; window.__settles = [];").unwrap();
    }
}

/// What `setRefresh` has been called with, in order; NaN stands for null.
fn refresh_calls() -> Vec<f64> {
    let list = js_sys::eval("window.__refreshCalls.map(f => f === null ? NaN : f)").unwrap();
    js_sys::Array::from(&list).iter().filter_map(|v| v.as_f64()).collect()
}

fn asked_for_sixty(calls: &[f64]) -> bool {
    calls.last().is_some_and(|f| f.is_nan())
}

/// The shell says the TV has settled.
async fn settle() {
    js_sys::eval("window.__settles.splice(0).forEach(r => r())").unwrap();
    TimeoutFuture::new(10).await;
}

fn opacity(el: &web_sys::HtmlElement) -> String {
    web_sys::window().unwrap().get_computed_style(el).unwrap().unwrap().get_property_value("opacity").unwrap()
}

struct FilmStage {
    launcher: Launcher,
    playing: RwSignal<Option<String>>,
    container: web_sys::HtmlElement,
    black: web_sys::HtmlElement,
}

impl FilmStage {
    fn mount() -> Self {
        let doc = web_sys::window().unwrap().document().unwrap();
        let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
        doc.body().unwrap().append_child(&container).unwrap();
        let playing = create_rw_signal(None::<String>);
        let launcher = Launcher::new(playing, create_rw_signal(None::<Opening>));
        leptos::mount_to(container.clone(), move || view! { <LaunchStage launcher /> });
        let black = find(&container, ".launch-black").unwrap();
        // What the stylesheet does; it isn't loaded here.
        black.style().set_property("opacity", "0").unwrap();
        Self { launcher, playing, container, black }
    }

    /// Play a film with this frame rate, and carry it through to `RevealContent`.
    async fn reveal(&self, rate: Option<f64>) {
        self.launcher.play_film(&film(), PlayFrom::Start, Source::default());
        self.launcher.note_frame_rate(rate);
        self.launcher.send(Event::Ready);
        // Past the lift, straight to the rush: its black is what matters here.
        self.launcher.send(Event::LiftDone);
        let mut waited = 0;
        while self.launcher.phase.get_untracked() != Phase::Content && waited < 3_000 {
            TimeoutFuture::new(20).await;
            waited += 20;
        }
        assert_eq!(self.launcher.phase.get_untracked(), Phase::Content, "the film goes in");
    }

    fn done(self) {
        js_sys::eval("delete window.__HOMEPLAYER_BRIDGE__").unwrap();
        self.container.remove();
    }
}

#[wasm_bindgen_test]
async fn a_film_waits_under_the_black_until_the_tv_settles() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(Some(23.976)).await;
    TimeoutFuture::new(30).await;

    assert_eq!(refresh_calls(), vec![23.976]);
    assert!(stage.launcher.held.get_untracked(), "held until the TV has settled");
    assert_eq!(opacity(&stage.black), "1", "still black");
    assert!(stage.launcher.refresh_switching());
    TimeoutFuture::new(150).await;
    assert!(stage.launcher.held.get_untracked());
    assert_eq!(opacity(&stage.black), "1");

    settle().await;
    assert!(!stage.launcher.held.get_untracked(), "the film starts");
    assert!(!stage.launcher.refresh_switching());
    TimeoutFuture::new(400).await;
    assert_eq!(opacity(&stage.black), "0", "the black has faded");
    assert_eq!(refresh_calls(), vec![23.976], "nothing more until it is closed");
    stage.done();
}

#[wasm_bindgen_test]
async fn a_film_without_a_frame_rate_reveals_as_before() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(None).await;

    assert!(refresh_calls().is_empty());
    assert!(!stage.launcher.held.get_untracked());
    TimeoutFuture::new(400).await;
    assert_eq!(opacity(&stage.black), "0");

    stage.launcher.player_closed();
    assert_eq!(stage.playing.get_untracked(), None, "closed at once");
    assert_eq!(stage.launcher.phase.get_untracked(), Phase::Idle);
    assert!(refresh_calls().is_empty(), "nothing to put back");
    stage.done();
}

#[wasm_bindgen_test]
async fn a_host_without_the_bridge_method_reveals_as_before() {
    install_refresh_bridge(false);
    let stage = FilmStage::mount();
    stage.reveal(Some(23.976)).await;

    assert!(!stage.launcher.held.get_untracked());
    TimeoutFuture::new(400).await;
    assert_eq!(opacity(&stage.black), "0");
    stage.launcher.player_closed();
    assert_eq!(stage.playing.get_untracked(), None);
    stage.done();
}

#[wasm_bindgen_test]
async fn closing_a_matched_film_goes_home_under_the_black() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(Some(24.0)).await;
    settle().await;
    TimeoutFuture::new(400).await;

    stage.launcher.player_closed();
    assert!(stage.launcher.refresh_switching());
    TimeoutFuture::new(50).await;
    // The black rises first; the TV is left alone until it is up.
    assert_eq!(refresh_calls(), vec![24.0]);
    assert!(stage.playing.get_untracked().is_some(), "still up behind the black");
    TimeoutFuture::new(350).await;
    assert_eq!(opacity(&stage.black), "1");
    assert!(asked_for_sixty(&refresh_calls()), "60 Hz is asked for at black");
    assert!(stage.playing.get_untracked().is_some(), "home only once it has settled");

    // A second press while leaving is the same exit.
    stage.launcher.player_closed();
    assert_eq!(refresh_calls().len(), 2);

    settle().await;
    assert_eq!(stage.playing.get_untracked(), None, "the film is gone");
    assert_eq!(stage.launcher.phase.get_untracked(), Phase::Idle, "home");
    assert!(!stage.launcher.held.get_untracked());
    assert!(!stage.launcher.refresh_switching());
    TimeoutFuture::new(400).await;
    assert_eq!(opacity(&stage.black), "0", "home fades up");
    stage.done();
}

#[wasm_bindgen_test]
async fn closing_an_unmatched_film_touches_nothing() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(None).await;
    TimeoutFuture::new(400).await;

    stage.launcher.player_closed();
    assert_eq!(stage.playing.get_untracked(), None);
    TimeoutFuture::new(50).await;
    assert!(refresh_calls().is_empty());
    stage.done();
}

/// Back while the TV is still changing: the film never starts, and 60 Hz is
/// asked for once the switch it was waiting on is over.
#[wasm_bindgen_test]
async fn back_during_the_settle_goes_home_once_it_has_settled() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(Some(23.976)).await;
    TimeoutFuture::new(30).await;

    stage.launcher.player_closed();
    TimeoutFuture::new(30).await;
    assert_eq!(refresh_calls(), vec![23.976], "the switch under way is left to finish");
    assert!(stage.launcher.held.get_untracked(), "the film doesn't start");

    settle().await;
    TimeoutFuture::new(50).await;
    assert!(stage.launcher.held.get_untracked(), "not even once the TV has settled");
    assert_eq!(opacity(&stage.black), "1", "still black");
    let calls = refresh_calls();
    assert_eq!(calls.len(), 2);
    assert!(asked_for_sixty(&calls));

    settle().await;
    assert_eq!(stage.playing.get_untracked(), None, "the player is unmounted");
    assert_eq!(stage.launcher.phase.get_untracked(), Phase::Idle, "home");
    assert!(!stage.launcher.held.get_untracked());
    TimeoutFuture::new(400).await;
    assert_eq!(opacity(&stage.black), "0", "home fades up");
    stage.done();
}

#[wasm_bindgen_test]
async fn a_matched_film_ending_goes_back_to_sixty() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(Some(24.0)).await;
    settle().await;
    stage.launcher.film_ended();
    TimeoutFuture::new(400).await;
    assert!(asked_for_sixty(&refresh_calls()));
    settle().await;
    assert_eq!(stage.playing.get_untracked(), None);
    assert_eq!(stage.launcher.phase.get_untracked(), Phase::Idle);
    stage.done();
}

/// A film that dies says why, and stays until Back, which puts the TV back.
#[wasm_bindgen_test]
async fn a_matched_film_s_error_stays_up_until_back() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(Some(24.0)).await;
    settle().await;
    TimeoutFuture::new(400).await;

    stage.launcher.player_failed("Video stream failed to load".into());
    TimeoutFuture::new(400).await;
    assert_eq!(refresh_calls(), vec![24.0], "the TV is left alone while it says why");
    assert!(stage.playing.get_untracked().is_some(), "the error is still up");
    assert_eq!(stage.launcher.phase.get_untracked(), Phase::Content);
    assert_eq!(opacity(&stage.black), "0", "and can be seen");

    stage.launcher.player_closed();
    TimeoutFuture::new(400).await;
    assert!(asked_for_sixty(&refresh_calls()), "Back puts it back");
    settle().await;
    assert_eq!(stage.playing.get_untracked(), None);
    assert_eq!(stage.launcher.phase.get_untracked(), Phase::Idle);
    stage.done();
}

/// An error while the TV is still changing: the black lifts on the message.
#[wasm_bindgen_test]
async fn an_error_during_the_settle_is_seen_once_it_has_settled() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(Some(24.0)).await;
    TimeoutFuture::new(30).await;

    stage.launcher.player_failed("Video stream failed to load".into());
    assert_eq!(opacity(&stage.black), "1", "still black until the TV has settled");
    settle().await;
    TimeoutFuture::new(400).await;
    assert_eq!(opacity(&stage.black), "0", "the message can be seen");
    assert!(stage.playing.get_untracked().is_some());
    assert_eq!(refresh_calls(), vec![24.0]);

    stage.launcher.player_closed();
    TimeoutFuture::new(400).await;
    assert!(asked_for_sixty(&refresh_calls()));
    settle().await;
    assert_eq!(stage.playing.get_untracked(), None);
    stage.done();
}

#[wasm_bindgen_test]
async fn an_unmatched_film_stays_on_its_last_frame() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(None).await;
    stage.launcher.film_ended();
    assert!(stage.playing.get_untracked().is_some(), "as before: it waits for Back");
    assert!(refresh_calls().is_empty());
    stage.done();
}

/// However the player's own state went away, the TV is put back.
#[wasm_bindgen_test]
async fn a_film_gone_some_other_way_still_goes_back_to_sixty() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(Some(24.0)).await;
    settle().await;

    stage.playing.set(None);
    TimeoutFuture::new(30).await;
    assert_eq!(stage.launcher.phase.get_untracked(), Phase::Idle);
    assert!(asked_for_sixty(&refresh_calls()));
    settle().await;
    stage.done();
}

/// A launch that fails before the reveal never switched: nothing to put back.
#[wasm_bindgen_test]
async fn a_launch_abandoned_before_the_reveal_never_touches_the_tv() {
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.launcher.play_film(&film(), PlayFrom::Start, Source::default());
    stage.launcher.note_frame_rate(Some(24.0));
    TimeoutFuture::new(100).await;
    stage.launcher.send(Event::Back);
    TimeoutFuture::new(400).await;
    assert_eq!(stage.launcher.phase.get_untracked(), Phase::Idle);
    assert!(refresh_calls().is_empty());
    stage.done();
}

/// With fades only, the switch is still hidden in the same black.
#[wasm_bindgen_test]
async fn with_fades_only_the_switch_is_hidden_all_the_same() {
    js_sys::eval("window.__HOMEPLAYER_MOTION__ = 'fades'").unwrap();
    install_refresh_bridge(true);
    let stage = FilmStage::mount();
    stage.reveal(Some(24.0)).await;
    TimeoutFuture::new(30).await;
    assert_eq!(refresh_calls(), vec![24.0]);
    assert_eq!(opacity(&stage.black), "1");
    settle().await;
    TimeoutFuture::new(400).await;
    assert_eq!(opacity(&stage.black), "0");

    stage.launcher.player_closed();
    TimeoutFuture::new(400).await;
    assert_eq!(opacity(&stage.black), "1");
    assert!(asked_for_sixty(&refresh_calls()));
    settle().await;
    TimeoutFuture::new(400).await;
    assert_eq!(opacity(&stage.black), "0");
    stage.done();
    js_sys::eval("delete window.__HOMEPLAYER_MOTION__").unwrap();
}
