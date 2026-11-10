//! The fade home after a film. Apart from `film_refresh_test`, which is near
//! the test runner's time limit.

use gloo_timers::future::TimeoutFuture;
use home_player_web::components::details_page::{Opening, PlayFrom};
use home_player_web::launcher::{LaunchStage, Launcher, Source};
use home_player_web::model::Item;
use home_player_web::transition::{Event, Phase};
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn film() -> Item {
    serde_json::from_str(r#"{"id":"jellyfin:movie:m","title":"M","type":"movie","action":{"type":"url","value":"/play/jellyfin/m"}}"#).unwrap()
}

/// Play during the home fade: the fade's end must not take the next launch's black.
#[wasm_bindgen_test]
async fn a_new_launch_during_the_home_fade_keeps_its_black() {
    js_sys::eval(
        r#"
        window.__settles = [];
        window.__HOMEPLAYER_BRIDGE__ = {
            capabilities: () => [],
            launch: () => Promise.resolve(),
            setRefresh: () => new Promise((resolve) => window.__settles.push(resolve)),
        };
        // The new launch's picture stays undecoded: the stage is not reset before
        // the old fade ends, and a real rush would be free to start.
        window.__realDecode = HTMLImageElement.prototype.decode;
        HTMLImageElement.prototype.decode = () => new Promise(() => {});
        "#,
    )
    .unwrap();
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    let playing = create_rw_signal(None::<String>);
    let launcher = Launcher::new(playing, create_rw_signal(None::<Opening>));
    leptos::mount_to(container.clone(), move || view! { <LaunchStage launcher /> });
    let black: web_sys::HtmlElement = container.query_selector(".launch-black").unwrap().unwrap().dyn_into().unwrap();
    black.style().set_property("opacity", "0").unwrap();

    launcher.play_film(&film(), PlayFrom::Start, Source::default());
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

    launcher.player_closed();
    TimeoutFuture::new(400).await; // black has risen, 60 Hz asked for
    settle();
    TimeoutFuture::new(50).await; // into the fade home
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);

    launcher.play_film(&film(), PlayFrom::Start, Source { picture: Some("/hangs.jpg".into()), ..Default::default() });
    js_sys::Reflect::set(&js_sys::global(), &"__nextBlack".into(), &black).unwrap();
    js_sys::eval("window.__nextBlack.animate([{opacity: 1}, {opacity: 1}], {duration: 4000, fill: 'both'})").unwrap();

    TimeoutFuture::new(500).await;
    let count = js_sys::eval("window.__nextBlack.getAnimations().length").unwrap().as_f64().unwrap();
    assert!(count >= 1.0, "the old fade's end cancelled the new launch's black");

    js_sys::eval(
        "HTMLImageElement.prototype.decode = window.__realDecode; \
         delete window.__HOMEPLAYER_BRIDGE__; delete window.__nextBlack;",
    )
    .unwrap();
    container.remove();
}
