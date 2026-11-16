use home_player_web::components::details_page::{Opening, PlayFrom};
use home_player_web::launcher::{error_note, LaunchStage, Launcher, Source};
use home_player_web::motion::Rect;
use home_player_web::transition::Event;
use home_player_web::model::Item;
use home_player_web::transition::Phase;
use leptos::*;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn film() -> Item {
    serde_json::from_str(r#"{"id":"jellyfin:movie:m","title":"M","type":"movie","action":{"type":"url","value":"/play/jellyfin/m"}}"#).unwrap()
}

#[wasm_bindgen_test]
fn a_player_error_fails_the_launch_at_once() {
    let playing = create_rw_signal(None::<String>);
    let details = create_rw_signal(None::<Opening>);
    let launcher = Launcher::new(playing, details);
    launcher.play_film(&film(), PlayFrom::Resume, Source::default());
    assert_eq!(launcher.phase.get_untracked(), Phase::Lifting);
    assert_eq!(playing.get_untracked().as_deref(), Some("/play/jellyfin/m"));

    launcher.player_failed("Playback negotiation failed".into());
    assert!(matches!(launcher.phase.get_untracked(), Phase::Failed(_)));
    // The load is abandoned and the reason shown under the picture.
    assert_eq!(playing.get_untracked(), None);
    assert!(launcher.note.get_untracked().map(|n| n.error).unwrap_or(false));
}

#[wasm_bindgen_test]
fn closing_the_held_player_abandons_the_launch() {
    let playing = create_rw_signal(None::<String>);
    let details = create_rw_signal(None::<Opening>);
    let launcher = Launcher::new(playing, details);
    launcher.play_film(&film(), PlayFrom::Start, Source::default());
    launcher.player_closed();
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
    assert_eq!(playing.get_untracked(), None);
}

#[wasm_bindgen_test]
fn a_failure_says_how_to_get_out() {
    home_player_web::i18n::set_language("en");
    assert_eq!(error_note("Video stream failed to load"), "Video stream failed to load. Press Back to go home.");
    assert_eq!(error_note("It stopped."), "It stopped. Press Back to go home.");
    // The timeout's own message already says it.
    assert_eq!(error_note("Couldn't start. Press Back to go home."), "Couldn't start. Press Back to go home.");
}

/// Back, then Play again at once: the first launch's fade-out must not leave
/// the second's picture invisible.
#[wasm_bindgen_test]
async fn a_launch_right_after_backing_out_shows_its_picture() {
    use gloo_timers::future::TimeoutFuture;
    use wasm_bindgen::JsCast;
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    let playing = create_rw_signal(None::<String>);
    let details = create_rw_signal(None::<Opening>);
    let launcher = Launcher::new(playing, details);
    leptos::mount_to(container.clone(), move || view! { <LaunchStage launcher /> });
    let source = || Source {
        rect: Some(Rect { left: 100.0, top: 100.0, width: 200.0, height: 300.0 }),
        ..Default::default()
    };

    launcher.play_film(&film(), PlayFrom::Resume, source());
    TimeoutFuture::new(150).await;
    launcher.send(Event::Back);
    TimeoutFuture::new(30).await;
    launcher.play_film(&film(), PlayFrom::Resume, source());
    TimeoutFuture::new(60).await;

    let flyer = doc.query_selector(".launch-flyer").unwrap().unwrap();
    let style = web_sys::window().unwrap().get_computed_style(&flyer).unwrap().unwrap();
    assert_eq!(style.get_property_value("opacity").unwrap(), "1");
    // Nothing left over on the shade either (the stylesheet isn't loaded here,
    // so its resting opacity can't be read; a leftover animation can).
    let left_over = js_sys::eval("document.querySelector('.launch-shade').getAnimations().length").unwrap();
    assert_eq!(left_over.as_f64(), Some(0.0));
    container.remove();
}

fn mount_stage(launcher: Launcher) -> web_sys::HtmlElement {
    use wasm_bindgen::JsCast;
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    leptos::mount_to(container.clone(), move || view! { <LaunchStage launcher /> });
    container
}

/// A picture that decodes at once, so the lift isn't waiting on a network.
const PIXEL: &str = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

fn page_source() -> Source {
    Source {
        picture: Some(PIXEL.into()),
        rect: Some(Rect { left: 100.0, top: 100.0, width: 200.0, height: 300.0 }),
        ..Default::default()
    }
}

/// Play on a game's page: the poster waits in the spotlight until the stream
/// starts, then goes in. Backing out or failing lets the launch go, once.
/// One test, as the stage is found by selector and tests run side by side.
#[wasm_bindgen_test]
async fn a_game_waits_in_the_spotlight_until_the_stream_starts() {
    home_player_web::i18n::set_language("en");
    use gloo_timers::future::TimeoutFuture;
    use std::cell::Cell;
    use std::rc::Rc;
    let playing = create_rw_signal(None::<String>);
    let details = create_rw_signal(None::<Opening>);
    let launcher = Launcher::new(playing, details);
    let container = mount_stage(launcher);
    // A shell bridge that only records, so no stream or window is touched.
    js_sys::eval(
        r#"
        window.__bridgeCalls = [];
        window.__HOMEPLAYER_BRIDGE__ = {
            capabilities: () => [],
            stopStream: () => { window.__bridgeCalls.push("stopStream"); return Promise.resolve(); },
            holdFront: (hold) => { window.__bridgeCalls.push("holdFront " + hold); return Promise.resolve(); },
            reveal: () => { window.__bridgeCalls.push("reveal"); return Promise.resolve(); },
        };
        "#,
    )
    .unwrap();
    let calls = || -> Vec<String> {
        let list = js_sys::eval("window.__bridgeCalls.splice(0)").unwrap();
        js_sys::Array::from(&list).iter().filter_map(|v| v.as_string()).collect()
    };
    let abandoned = Rc::new(Cell::new(0));
    let spawned_seen = Rc::new(Cell::new(false));
    let let_go = || {
        let (count, seen) = (abandoned.clone(), spawned_seen.clone());
        Rc::new(move |spawned: bool| {
            count.set(count.get() + 1);
            seen.set(spawned);
        }) as Rc<dyn Fn(bool)>
    };

    launcher.play_game(page_source(), let_go());
    assert_eq!(launcher.phase.get_untracked(), Phase::Lifting);
    // Nothing loads in the player for a game.
    assert_eq!(playing.get_untracked(), None);
    TimeoutFuture::new(1_300).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
    assert_eq!(launcher.spotlight.get_untracked().as_deref(), Some(PIXEL));

    // A stream nobody started for this launch (a stale Moonlight) doesn't take it in.
    launcher.stream_started();
    assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
    let token = launcher.dispatch_token();
    assert!(launcher.still_launching(token));
    launcher.stream_spawned(token);
    launcher.stream_started();
    assert_eq!(launcher.phase.get_untracked(), Phase::Committing);
    assert_eq!(launcher.spotlight.get_untracked(), None);
    TimeoutFuture::new(900).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Content);
    // In, so nothing to let go of.
    assert_eq!(abandoned.get(), 0);

    assert!(calls().contains(&"reveal".to_string()));

    // The in-game menu brought the kiosk home: off the black, the game still on.
    launcher.came_home();
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
    // Its end later changes nothing.
    launcher.stream_ended(true);
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
    TimeoutFuture::new(400).await;

    // Back once Moonlight was started for it: the stream is stopped, its window
    // no longer held, and a hold finishing late finds the launch gone.
    launcher.play_game(page_source(), let_go());
    let token = launcher.dispatch_token();
    launcher.stream_spawned(token);
    launcher.send(Event::Back);
    TimeoutFuture::new(20).await;
    assert_eq!(calls(), vec!["stopStream".to_string(), "holdFront false".to_string()]);
    assert!(!launcher.still_launching(token));
    assert_eq!(abandoned.get(), 1);
    assert!(spawned_seen.get(), "told its stream was stopped, so the claim is kept as ready");
    TimeoutFuture::new(400).await;

    // Back while the hold is still being set up: nothing of this launch's was
    // spawned, so a stream already running (another game) is left alone.
    launcher.play_game(page_source(), let_go());
    let token = launcher.dispatch_token();
    launcher.send(Event::Back);
    // The hold finishing late spawns nothing for it.
    launcher.stream_spawned(token);
    TimeoutFuture::new(20).await;
    assert_eq!(calls(), vec!["holdFront false".to_string()]);
    assert!(!spawned_seen.get());
    assert_eq!(abandoned.get(), 2);
    TimeoutFuture::new(400).await;

    // Back while waiting lets the launch go.
    launcher.play_game(page_source(), let_go());
    TimeoutFuture::new(50).await;
    launcher.send(Event::Back);
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
    assert_eq!(abandoned.get(), 3);
    assert_eq!(launcher.spotlight.get_untracked(), None);
    // Nothing was started, so nothing to stop.
    TimeoutFuture::new(20).await;
    assert_eq!(calls(), vec!["holdFront false".to_string()]);
    TimeoutFuture::new(400).await;

    // A failure lets it go at once and says why, stopping its stream so a late
    // Moonlight can't cover the reason; Back afterwards only goes home.
    launcher.play_game(page_source(), let_go());
    launcher.stream_spawned(launcher.dispatch_token());
    launcher.send(Event::Failed("The stream stopped before the game started.".into()));
    assert_eq!(abandoned.get(), 4);
    TimeoutFuture::new(20).await;
    assert!(calls().contains(&"stopStream".to_string()));
    let note = launcher.note.get_untracked().expect("the reason");
    assert_eq!(note.text, "The stream stopped before the game started. Press Back to go home.");
    launcher.send(Event::Back);
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
    assert_eq!(abandoned.get(), 4);
    TimeoutFuture::new(400).await;
    js_sys::eval("delete window.__HOMEPLAYER_BRIDGE__").unwrap();
    container.remove();
}

/// Moonlight stopped by the kiosk itself (Back or a failure) says nothing of its
/// own, so the launcher says it ended, or the TV would stay marked as in use.
#[wasm_bindgen_test]
fn stopping_a_launch_s_own_stream_says_it_ended() {
    use std::cell::Cell;
    use std::rc::Rc;
    let playing = create_rw_signal(None::<String>);
    let details = create_rw_signal(None::<Opening>);
    let launcher = Launcher::new(playing, details);
    let stopped = Rc::new(Cell::new(0));
    let count = stopped.clone();
    launcher.on_stream_stopped(move || count.set(count.get() + 1));

    // Nothing spawned for it: nothing stopped, nothing to say.
    launcher.play_game(Source::default(), Rc::new(|_| {}));
    launcher.send(Event::Back);
    assert_eq!(stopped.get(), 0);

    launcher.play_game(Source::default(), Rc::new(|_| {}));
    launcher.stream_spawned(launcher.dispatch_token());
    launcher.send(Event::Back);
    assert_eq!(stopped.get(), 1);

    // A failure stops it too, once.
    launcher.play_game(Source::default(), Rc::new(|_| {}));
    launcher.stream_spawned(launcher.dispatch_token());
    launcher.send(Event::Failed("The stream stopped before the game started.".into()));
    launcher.send(Event::Back);
    assert_eq!(stopped.get(), 2);
}

/// A lift that can't finish its motion (no stage, or its animation cancelled,
/// as a busy compositor may) still goes on to wait, with its timeout, rather
/// than sitting lifting forever.
#[wasm_bindgen_test]
async fn a_lift_cut_short_still_goes_on_to_wait() {
    use gloo_timers::future::TimeoutFuture;
    let playing = create_rw_signal(None::<String>);
    let details = create_rw_signal(None::<Opening>);
    let launcher = Launcher::new(playing, details);

    // No stage at all.
    launcher.play_film(&film(), PlayFrom::Resume, page_source());
    TimeoutFuture::new(50).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
    launcher.send(Event::Back);
    TimeoutFuture::new(400).await;

    // The flyer's animation cancelled mid-lift.
    let container = mount_stage(launcher);
    launcher.play_film(&film(), PlayFrom::Resume, page_source());
    TimeoutFuture::new(60).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Lifting);
    js_sys::eval("document.querySelector('.launch-flyer').getAnimations().forEach(a => a.cancel())").unwrap();
    TimeoutFuture::new(50).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
    launcher.send(Event::Back);
    TimeoutFuture::new(400).await;
    container.remove();
}

#[wasm_bindgen_test]
fn a_failure_says_how_to_get_out_in_swedish() {
    home_player_web::i18n::set_language("sv");
    assert_eq!(
        error_note("Streamen avbröts"),
        "Streamen avbröts. Tryck på Tillbaka för att gå till startsidan."
    );
    // The hint is said once, in the language it was said in.
    let once = error_note("Det gick inte att starta.");
    assert_eq!(error_note(&once), once);
    home_player_web::i18n::set_language("en");
}

fn titled_film() -> Item {
    serde_json::from_str(
        r#"{"id":"jellyfin:ep:e","title":"Test Film","subtitle":"S1 E2","type":"movie","action":{"type":"url","value":"/play/jellyfin/e"}}"#,
    )
    .unwrap()
}

fn mount_div() -> web_sys::HtmlElement {
    use wasm_bindgen::JsCast;
    let doc = web_sys::window().unwrap().document().unwrap();
    let c = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&c).unwrap();
    c
}

fn text_of(c: &web_sys::HtmlElement, sel: &str) -> Option<String> {
    c.query_selector(sel).unwrap().and_then(|e| e.text_content())
}

/// The wiring lib.rs uses: the capsule's title and subtitle derive from the launcher.
#[wasm_bindgen_test]
fn playing_a_film_shows_its_title_in_the_capsule() {
    use home_player_web::components::player_view::PlayerView;
    let launcher = Launcher::new(create_rw_signal(None::<String>), create_rw_signal(None::<Opening>));
    let c = mount_div();
    leptos::mount_to(c.clone(), move || {
        view! {
            <PlayerView play_pause=create_rw_signal(0u32) url="http://example.com/video.mp4".to_string()
                base="http://example.com".to_string()
                title=Signal::derive(move || launcher.now_playing.get().map(|n| n.0))
                subtitle=Signal::derive(move || launcher.now_playing.get().and_then(|n| n.1))
                on_close=Callback::new(|_| {}) />
        }
    });
    assert_eq!(text_of(&c, ".capsule-title"), None);
    launcher.play_film(&titled_film(), PlayFrom::Start, Source::default());
    assert_eq!(text_of(&c, ".capsule-title").as_deref(), Some("Test Film"));
    assert_eq!(text_of(&c, ".capsule-subtitle").as_deref(), Some("S1 E2"));
    c.remove();
}

/// A film that actually started (matched, settled) clears its title when it leaves.
#[wasm_bindgen_test]
async fn a_film_that_played_clears_its_title_on_leaving() {
    use gloo_timers::future::TimeoutFuture;
    use home_player_web::transition::Event;
    use wasm_bindgen::JsCast;
    js_sys::eval(
        r#"
        window.__settles = [];
        window.__HOMEPLAYER_BRIDGE__ = {
            capabilities: () => [],
            launch: () => Promise.resolve(),
            setRefresh: () => new Promise((resolve) => window.__settles.push(resolve)),
        };
        "#,
    )
    .unwrap();
    let container = mount_div();
    let playing = create_rw_signal(None::<String>);
    let launcher = Launcher::new(playing, create_rw_signal(None::<Opening>));
    leptos::mount_to(container.clone(), move || view! { <LaunchStage launcher /> });
    let black: web_sys::HtmlElement = container.query_selector(".launch-black").unwrap().unwrap().dyn_into().unwrap();
    black.style().set_property("opacity", "0").unwrap();
    launcher.play_film(&titled_film(), PlayFrom::Start, Source::default());
    launcher.note_frame_rate(Some(24.0));
    launcher.send(Event::Ready);
    launcher.send(Event::LiftDone);
    let mut waited = 0;
    while launcher.phase.get_untracked() != Phase::Content && waited < 3_000 {
        TimeoutFuture::new(20).await;
        waited += 20;
    }
    assert_eq!(launcher.phase.get_untracked(), Phase::Content);
    let settle = || js_sys::eval("window.__settles.splice(0).forEach(r => r())").unwrap();
    TimeoutFuture::new(30).await;
    settle();
    TimeoutFuture::new(400).await;
    assert!(playing.get_untracked().is_some());
    assert!(launcher.now_playing.get_untracked().is_some());

    launcher.player_closed();
    TimeoutFuture::new(400).await;
    settle();
    let mut waited = 0;
    while playing.get_untracked().is_some() && waited < 3_000 {
        TimeoutFuture::new(20).await;
        waited += 20;
    }
    assert_eq!(playing.get_untracked(), None);
    assert_eq!(launcher.now_playing.get_untracked(), None);
    js_sys::eval("delete window.__HOMEPLAYER_BRIDGE__").unwrap();
    container.remove();
}
