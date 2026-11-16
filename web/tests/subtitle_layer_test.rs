use home_player_web::components::subtitle_layer::SubtitleLayer;
use home_player_web::player::apply_text_modes;
use home_player_web::player_fmt::CueSpan;
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn mount_container() -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let c = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&c).unwrap();
    c
}

fn span(text: &str, italic: bool) -> CueSpan {
    CueSpan { text: text.into(), italic }
}

#[wasm_bindgen_test]
fn subtitle_layer_renders_lines_and_italics() {
    let container = mount_container();
    let lines = RwSignal::new(vec![
        vec![span("Run", true), span(", Frodo", false)],
        vec![],
        vec![span("now", false)],
    ]);
    let raised = RwSignal::new(false);
    let _h = leptos::mount_to(container.clone(), move || {
        view! { <SubtitleLayer lines=lines.into() raised=raised.into() /> }
    });
    let rows = container.query_selector_all(".subtitle-line").unwrap();
    assert_eq!(rows.length(), 2);
    let first = container.query_selector(".subtitle-line i").unwrap().unwrap();
    assert_eq!(first.text_content().unwrap(), "Run");
    container.remove();
}

#[wasm_bindgen_test]
fn subtitle_layer_raised_class_follows_signal() {
    let container = mount_container();
    let lines = RwSignal::new(vec![vec![span("x", false)]]);
    let raised = RwSignal::new(true);
    let _h = leptos::mount_to(container.clone(), move || {
        view! { <SubtitleLayer lines=lines.into() raised=raised.into() /> }
    });
    let layer = container.query_selector(".subtitle-layer").unwrap().unwrap();
    assert!(layer.class_list().contains("raised"));
    raised.set(false);
    assert!(!layer.class_list().contains("raised"));
    container.remove();
}

#[wasm_bindgen_test]
fn apply_text_modes_hides_the_active_track() {
    let doc = web_sys::window().unwrap().document().unwrap();
    let video = doc.create_element("video").unwrap();
    let mk = |idx: i64| {
        let t = doc.create_element("track").unwrap();
        t.set_attribute("kind", "subtitles").unwrap();
        t.set_attribute("data-sub-index", &idx.to_string()).unwrap();
        t.set_attribute("src", "data:text/vtt,WEBVTT%0A%0A00:00.000%20--%3E%2000:10.000%0AHello").unwrap();
        video.append_child(&t).unwrap();
        t.dyn_into::<web_sys::HtmlTrackElement>().unwrap()
    };
    let t1 = mk(1);
    let t2 = mk(2);
    doc.body().unwrap().append_child(&video).unwrap();
    let video: web_sys::HtmlVideoElement = video.dyn_into().unwrap();
    let active = apply_text_modes(&video, Some(2)).expect("active track");
    assert_eq!(active.mode(), web_sys::TextTrackMode::Hidden);
    assert_eq!(t2.track().unwrap().mode(), web_sys::TextTrackMode::Hidden);
    assert_eq!(t1.track().unwrap().mode(), web_sys::TextTrackMode::Disabled);
    video.remove();
}

#[wasm_bindgen_test]
fn cue_list_lines_reads_cue_text() {
    let doc = web_sys::window().unwrap().document().unwrap();
    let video: web_sys::HtmlVideoElement = doc.create_element("video").unwrap().dyn_into().unwrap();
    doc.body().unwrap().append_child(&video).unwrap();
    let track = video.add_text_track(web_sys::TextTrackKind::Subtitles);
    track.set_mode(web_sys::TextTrackMode::Hidden);
    let cue = web_sys::VttCue::new(0.0, 100.0, "<i>Run</i>, Frodo\nnow").unwrap();
    track.add_cue(&cue);
    let lines = home_player_web::components::player_view::cue_list_lines(&track.cues().unwrap());
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0][0], span("Run", true));
    assert_eq!(lines[1][0], span("now", false));
    video.remove();
}
