//! The hiccup numbers: posted every 30 s of playing, and carried across a
//! re-negotiation.

use gloo_timers::future::TimeoutFuture;
use home_player_web::components::player_view::PlayerView;
use leptos::Callback;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn fire(video: &web_sys::HtmlVideoElement, name: &str) {
    video.dispatch_event(&web_sys::Event::new(name).unwrap()).unwrap();
}

fn posts() -> u32 {
    js_sys::eval("window.__stats").unwrap().as_f64().unwrap() as u32
}

fn find(container: &web_sys::HtmlElement, selector: &str) -> web_sys::HtmlElement {
    container.query_selector(selector).unwrap().expect(selector).dyn_into().unwrap()
}

#[wasm_bindgen_test]
async fn the_stats_keep_coming_after_an_audio_change() {
    js_sys::eval(
        r#"
        window.__stats = 0;
        window.__realFetch = window.fetch;
        window.__realSetTimeout = window.setTimeout;
        // The stats loop's 30 s wait, in test time.
        window.setTimeout = (f, ms, ...rest) => window.__realSetTimeout(f, ms === 30000 ? 15 : ms, ...rest);
        window.fetch = (input) => {
            const url = typeof input === 'string' ? input : input.url;
            if (url.includes('/system/playback-stats')) {
                window.__stats += 1;
                return Promise.resolve(new Response('{}'));
            }
            if (url.includes('/report')) {
                return Promise.resolve(new Response('{}'));
            }
            return Promise.resolve(new Response(JSON.stringify({
                url: 'http://example.com/v.mp4',
                play_method: 'direct',
                audio_tracks: [
                    {index: 1, language: 'eng', title: 'English'},
                    {index: 2, language: 'swe', title: 'Swedish'},
                ],
                audio_stream_index: 1,
                session: {
                    report_url: '/report/x', play_session_id: 's', media_source_id: 'm',
                    runtime_ticks: 1000, resume_ticks: 0,
                },
            }), {headers: {'Content-Type': 'application/json'}}));
        };
        "#,
    )
    .unwrap();
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <PlayerView play_pause=leptos::create_rw_signal(0u32) url="/play/jellyfin/abc".to_string()
                base="http://127.0.0.1:9600".to_string() on_close=Callback::new(|_| {}) />
        }
    });
    let video: web_sys::HtmlVideoElement = find(&container, "video.player-video").dyn_into().unwrap();
    // A source-less headless video never plays, so it says it does.
    js_sys::Reflect::set(&js_sys::global(), &"__v".into(), &video).unwrap();
    js_sys::eval(
        "Object.defineProperty(window.__v, 'paused', {get: () => false}); \
         window.__v.getVideoPlaybackQuality = () => ({droppedVideoFrames: 0, totalVideoFrames: 100});",
    )
    .unwrap();
    TimeoutFuture::new(50).await;

    fire(&video, "playing");
    TimeoutFuture::new(120).await;
    let first = posts();
    assert!(first >= 2, "the loop posts while playing, posted {first}");

    find(&container, "[data-testid='player-tracks']").click();
    TimeoutFuture::new(20).await;
    find(&container, "[data-testid='audio-option-1']").click();
    TimeoutFuture::new(50).await;
    fire(&video, "playing");
    let before = posts();
    TimeoutFuture::new(120).await;
    assert!(posts() - before >= 2, "the stats stopped after the audio change");

    js_sys::eval(
        "window.fetch = window.__realFetch; window.setTimeout = window.__realSetTimeout; \
         delete window.__v;",
    )
    .unwrap();
    container.remove();
}
