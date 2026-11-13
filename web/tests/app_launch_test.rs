use gloo_timers::future::TimeoutFuture;
use home_player_web::app_events::AppEvent;
use home_player_web::components::app_launch::app_colour;
use home_player_web::components::details_page::Opening;
use home_player_web::launcher::{LaunchStage, Launcher};
use home_player_web::model::Item;
use home_player_web::motion::Rect;
use home_player_web::transition::{Event, Phase};
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// So many pixels of one RGBA colour.
type Run = ((u8, u8, u8, u8), usize);

fn pixels(colours: &[Run]) -> Vec<u8> {
    colours.iter().flat_map(|((r, g, b, a), n)| std::iter::repeat_n([*r, *g, *b, *a], *n).flatten()).collect()
}

#[wasm_bindgen_test]
fn app_colour_picks_dominant() {
    let icon = pixels(&[((0x1d, 0x4d, 0x33, 255), 90), ((255, 255, 255, 255), 6), ((200, 40, 40, 255), 4)]);
    assert_eq!(app_colour(&icon), Some((29, 77, 51)));
    // A round icon's transparent corners count for nothing, whatever they hold.
    let round = pixels(&[((0x1d, 0x4d, 0x33, 255), 60), ((230, 20, 20, 0), 40)]);
    assert_eq!(app_colour(&round), Some((29, 77, 51)));
    assert_eq!(app_colour(&pixels(&[((0, 0, 0, 0), 100)])), None);
    // An accent on a dark icon isn't its colour.
    assert_eq!(app_colour(&pixels(&[((20, 20, 22, 255), 95), ((0, 200, 0, 255), 5)])), None);
    // Greys are no colour to flood with.
    assert_eq!(app_colour(&pixels(&[((128, 128, 128, 255), 100)])), None);
}

fn svt_play() -> Item {
    serde_json::from_str(
        r#"{"id":"waydroid:se.svt.android.svtplay","title":"SVT Play","type":"app",
            "action":{"type":"exec","value":"android-launch se.svt.android.svtplay"}}"#,
    )
    .unwrap()
}

const CARD: Rect = Rect { left: 100.0, top: 100.0, width: 200.0, height: 300.0 };

/// A shell bridge that only records, so no app or window is touched.
fn install_bridge() {
    js_sys::eval(
        r#"
        window.__bridgeCalls = [];
        window.__HOMEPLAYER_BRIDGE__ = {
            capabilities: () => ["exec"],
            launch: (a) => { window.__bridgeCalls.push("launch " + a.value); return Promise.resolve(); },
            holdFront: (hold) => { window.__bridgeCalls.push("holdFront " + hold); return Promise.resolve(); },
            reveal: () => { window.__bridgeCalls.push("reveal"); return Promise.resolve(); },
            goHome: () => { window.__bridgeCalls.push("goHome"); return Promise.resolve(); },
            leaveApp: () => { window.__bridgeCalls.push("leaveApp"); return Promise.resolve(); },
        };
        "#,
    )
    .unwrap();
}

fn calls() -> Vec<String> {
    let list = js_sys::eval("window.__bridgeCalls.splice(0)").unwrap();
    js_sys::Array::from(&list).iter().filter_map(|v| v.as_string()).collect()
}

fn mount_stage() -> (Launcher, web_sys::HtmlElement) {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    let launcher = Launcher::new(create_rw_signal(None::<String>), create_rw_signal(None::<Opening>));
    leptos::mount_to(container.clone(), move || view! { <LaunchStage launcher /> });
    (launcher, container)
}

fn find(container: &web_sys::HtmlElement, selector: &str) -> Option<web_sys::HtmlElement> {
    container.query_selector(selector).unwrap().and_then(|e| e.dyn_into().ok())
}

#[wasm_bindgen_test]
async fn app_launch_failed_shows_error() {
    home_player_web::i18n::set_language("en");
    install_bridge();
    let (launcher, container) = mount_stage();

    launcher.play_app(&svt_play(), Some(CARD), None);
    assert_eq!(launcher.phase.get_untracked(), Phase::Lifting);
    TimeoutFuture::new(30).await;
    // The hold first, so the app's window opens behind the kiosk.
    assert_eq!(calls(), vec!["holdFront true", "launch android-launch se.svt.android.svtplay"]);
    // No icon: the title's tile goes to the middle instead.
    assert!(find(&container, ".app-icon .card-art-tile").is_some());

    launcher.app_event(AppEvent::Failed("draw-timeout".into()), None);
    assert!(matches!(launcher.phase.get_untracked(), Phase::Failed(_)));
    TimeoutFuture::new(20).await;
    // A window that turns up now must stay out of sight.
    assert_eq!(calls(), vec!["holdFront false"]);
    let text = find(&container, ".app-launch").unwrap().text_content().unwrap();
    assert!(text.contains("Couldn't open SVT Play. Press Back to go home."), "{text}");
    assert!(find(&container, ".app-spinner").is_none());
    let back = find(&container, ".app-launch [data-nav=\"back\"]").expect("a Back button");

    back.click();
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
    TimeoutFuture::new(20).await;
    // Android sent home and the hold let go, but the kiosk not sent to its own
    // home: focus stays where it was, in the Apps row.
    assert_eq!(calls(), vec!["leaveApp"]);
    TimeoutFuture::new(400).await;
    assert!(find(&container, ".app-launch").is_none(), "the colour is gone");

    js_sys::eval("delete window.__HOMEPLAYER_BRIDGE__").unwrap();
    container.remove();
}

#[wasm_bindgen_test]
async fn an_app_floods_from_its_card_and_is_revealed_once_drawn() {
    install_bridge();
    let (launcher, container) = mount_stage();
    let icon = js_sys::eval(
        "(() => { const c = document.createElement('canvas'); c.width = c.height = 8; \
         const x = c.getContext('2d'); x.fillStyle = '#1d4d33'; x.fillRect(0, 0, 8, 8); return c.toDataURL(); })()",
    )
    .unwrap()
    .as_string()
    .unwrap();

    // An app event with no app launch waiting means nothing.
    launcher.app_event(AppEvent::Ready, None);
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);

    launcher.play_app(&svt_play(), Some(CARD), Some(icon.clone()));
    TimeoutFuture::new(100).await;
    let flood = find(&container, ".app-flood").expect("the colour");
    assert_eq!(flood.style().get_property_value("background-color").unwrap(), "rgb(29, 77, 51)");
    assert_eq!(find(&container, ".app-icon img").unwrap().get_attribute("src").as_deref(), Some(icon.as_str()));
    // Drawn before the flood is over: in once it is, with no rush.
    launcher.app_event(AppEvent::Ready, None);
    assert_eq!(launcher.phase.get_untracked(), Phase::Lifting);
    TimeoutFuture::new(700).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Content);
    assert_eq!(calls(), vec!["holdFront true", "launch android-launch se.svt.android.svtplay", "reveal"]);
    // The colour stays under the app.
    assert!(find(&container, ".app-flood").is_some());

    // The kiosk back in front (Home over the app, or the app closing itself):
    // the colour fades back to home, once.
    assert!(launcher.app_left());
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
    assert!(!launcher.app_left());
    TimeoutFuture::new(400).await;
    assert!(find(&container, ".app-launch").is_none());

    // Back while waiting: the app is let go and never revealed.
    launcher.play_app(&svt_play(), Some(CARD), Some(icon));
    TimeoutFuture::new(900).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
    assert!(find(&container, ".app-spinner").is_some());
    launcher.send(Event::Back);
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
    launcher.app_event(AppEvent::Ready, None);
    TimeoutFuture::new(400).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
    assert_eq!(
        calls(),
        vec!["holdFront true", "launch android-launch se.svt.android.svtplay", "leaveApp"]
    );
    assert!(find(&container, ".app-launch").is_none());

    js_sys::eval("delete window.__HOMEPLAYER_BRIDGE__").unwrap();
    container.remove();
}

#[wasm_bindgen_test]
async fn no_spinner_over_the_flood_only_while_holding() {
    install_bridge();
    let (launcher, container) = mount_stage();

    launcher.play_app(&svt_play(), Some(CARD), None);
    TimeoutFuture::new(100).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Lifting);
    assert!(find(&container, ".app-flood").is_some());
    // The flood is the wait's own motion: no spinner over it.
    assert!(find(&container, ".app-spinner").is_none());
    TimeoutFuture::new(800).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
    assert!(find(&container, ".app-spinner").is_some());

    launcher.send(Event::Back);
    TimeoutFuture::new(400).await;
    calls();
    js_sys::eval("delete window.__HOMEPLAYER_BRIDGE__").unwrap();
    container.remove();
}

#[wasm_bindgen_test]
async fn a_flood_cut_short_still_goes_on_to_wait() {
    home_player_web::i18n::set_language("en");
    install_bridge();
    let (launcher, container) = mount_stage();

    launcher.play_app(&svt_play(), Some(CARD), None);
    TimeoutFuture::new(100).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Lifting);
    // The flood's animation never finishes (cancelled, as a busy compositor may).
    js_sys::eval("document.querySelectorAll('.app-flood, .app-icon').forEach(e => e.getAnimations().forEach(a => a.cancel()))")
        .unwrap();
    TimeoutFuture::new(50).await;
    // Waiting for the app, with its timeout armed, rather than lifting forever.
    assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
    let flood = find(&container, ".app-flood").unwrap();
    let clip = flood.style().get_property_value("clip-path").unwrap();
    assert!(clip.starts_with("inset(0px"), "{clip}");

    launcher.send(Event::Back);
    TimeoutFuture::new(400).await;
    calls();
    js_sys::eval("delete window.__HOMEPLAYER_BRIDGE__").unwrap();
    container.remove();
}

/// A, Back, then B while A's launcher is still answering: A's answer, named
/// for A, is not B's, so B neither shows unready nor fails for it.
#[wasm_bindgen_test]
async fn an_answer_for_an_app_backed_out_of_is_not_the_next_one_s() {
    install_bridge();
    let (launcher, container) = mount_stage();
    let other = "android-launch com.netflix.mediaclient";
    let svt = "android-launch se.svt.android.svtplay";

    launcher.play_app(&svt_play(), Some(CARD), None);
    TimeoutFuture::new(900).await;
    assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
    launcher.app_event(AppEvent::Ready, Some(other));
    assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
    launcher.app_event(AppEvent::Failed("boot-timeout".into()), Some(other));
    assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
    // Its own answer counts.
    launcher.app_event(AppEvent::Ready, Some(svt));
    assert_ne!(launcher.phase.get_untracked(), Phase::Holding);

    launcher.send(Event::Back);
    TimeoutFuture::new(400).await;
    calls();
    js_sys::eval("delete window.__HOMEPLAYER_BRIDGE__").unwrap();
    container.remove();
}
