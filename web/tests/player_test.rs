use home_player_web::player::is_hls;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn detects_m3u8() {
    assert!(is_hls("https://host/master.m3u8"));
    assert!(is_hls("https://host/master.M3U8?token=abc"));
}

#[wasm_bindgen_test]
fn direct_stream_is_not_hls() {
    assert!(!is_hls("https://host/video.mp4"));
    assert!(!is_hls("https://host/stream.mkv?x=1"));
}

// --- Playback negotiation (PlaybackInfo via backend /play endpoint) ---

use home_player_web::player::{
    detect_audio_codecs, detect_video_codecs, is_negotiation_url, negotiation_request_url,
};

#[wasm_bindgen_test]
fn negotiation_url_detected_by_play_path() {
    assert!(is_negotiation_url("/play/jellyfin/abc123"));
    assert!(is_negotiation_url("http://127.0.0.1:9600/play/jellyfin/abc123"));
}

#[wasm_bindgen_test]
fn stream_and_media_urls_are_not_negotiation() {
    assert!(!is_negotiation_url("/stream/jellyfin/Videos/x/master.m3u8"));
    assert!(!is_negotiation_url("https://host/video.mp4"));
    // "/play/" only counts in the path, not the query string.
    assert!(!is_negotiation_url("https://host/v.mp4?from=/play/x"));
}

#[wasm_bindgen_test]
fn negotiation_request_carries_codec_lists() {
    let url = negotiation_request_url(
        "http://127.0.0.1:9600/",
        "/play/jellyfin/abc",
        &["hevc".to_string(), "h264".to_string()],
        &["aac".to_string(), "mp3".to_string()],
        None,
        None,
        None,
    );
    assert_eq!(
        url,
        "http://127.0.0.1:9600/play/jellyfin/abc?video_codecs=hevc,h264&audio_codecs=aac,mp3"
    );
}

#[wasm_bindgen_test]
fn negotiation_request_carries_explicit_subtitle_index() {
    // Bitmap-subtitle opt-in: re-negotiation asks the server to burn in
    // exactly this stream.
    let url = negotiation_request_url(
        "http://127.0.0.1:9600",
        "/play/jellyfin/abc",
        &["h264".to_string()],
        &["aac".to_string()],
        Some(3),
        None,
        None,
    );
    assert_eq!(
        url,
        "http://127.0.0.1:9600/play/jellyfin/abc?video_codecs=h264&audio_codecs=aac&subtitle_stream_index=3"
    );
}

#[wasm_bindgen_test]
fn negotiation_request_carries_explicit_audio_index() {
    // Audio-track switch: re-negotiation asks the server for exactly this
    // audio stream.
    let url = negotiation_request_url(
        "http://127.0.0.1:9600",
        "/play/jellyfin/abc",
        &["h264".to_string()],
        &["aac".to_string()],
        None,
        Some(2),
        None,
    );
    assert_eq!(
        url,
        "http://127.0.0.1:9600/play/jellyfin/abc?video_codecs=h264&audio_codecs=aac&audio_stream_index=2"
    );
}

#[wasm_bindgen_test]
fn negotiation_request_carries_media_source_id() {
    // Jellyfin ignores AudioStreamIndex unless the request also names the
    // media source — re-negotiation passes the session's id back.
    let url = negotiation_request_url(
        "http://127.0.0.1:9600",
        "/play/jellyfin/abc",
        &["h264".to_string()],
        &["aac".to_string()],
        None,
        Some(2),
        Some("ms9"),
    );
    assert_eq!(
        url,
        "http://127.0.0.1:9600/play/jellyfin/abc?video_codecs=h264&audio_codecs=aac&audio_stream_index=2&media_source_id=ms9"
    );
}

#[wasm_bindgen_test]
fn detected_codecs_always_include_baseline() {
    // h264/aac are the guaranteed floor even if feature detection fails —
    // the backend needs a non-empty list to build a device profile.
    let video = detect_video_codecs();
    assert!(video.contains(&"h264".to_string()));
    let audio = detect_audio_codecs();
    assert!(audio.contains(&"aac".to_string()));
}

// --- Detachable attach (H2: hls.js must be destroyed on close, direct src
// must abort its range request, or the server keeps streaming/transcoding) ---

use home_player_web::player::attach_source;
use wasm_bindgen::JsCast;

fn make_video() -> web_sys::HtmlVideoElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let video = doc
        .create_element("video")
        .unwrap()
        .dyn_into::<web_sys::HtmlVideoElement>()
        .unwrap();
    doc.body().unwrap().append_child(&video).unwrap();
    video
}

#[wasm_bindgen_test]
fn attach_source_returns_handle_and_sets_direct_src() {
    let video = make_video();
    let handle = attach_source(&video, "http://example.com/video.mp4", None);
    assert!(!handle.is_hls());
    assert_eq!(video.src(), "http://example.com/video.mp4");
    video.remove();
}

// --- Text subtitle track switching ---

use home_player_web::player::apply_text_modes;

fn add_track(video: &web_sys::HtmlVideoElement, sub_index: i64) -> web_sys::HtmlTrackElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let track = doc
        .create_element("track")
        .unwrap()
        .dyn_into::<web_sys::HtmlTrackElement>()
        .unwrap();
    track.set_kind("subtitles");
    track.set_attribute("data-sub-index", &sub_index.to_string()).unwrap();
    video.append_child(&track).unwrap();
    track
}

#[wasm_bindgen_test]
fn apply_text_modes_selects_only_the_active_track() {
    let video = make_video();
    let t2 = add_track(&video, 2);
    let t3 = add_track(&video, 3);
    apply_text_modes(&video, Some(3));
    assert_eq!(t2.track().unwrap().mode(), web_sys::TextTrackMode::Disabled);
    // Hidden: cues still load and fire cuechange, the app draws them.
    assert_eq!(t3.track().unwrap().mode(), web_sys::TextTrackMode::Hidden);
    video.remove();
}

#[wasm_bindgen_test]
fn apply_text_modes_none_disables_everything() {
    let video = make_video();
    let t2 = add_track(&video, 2);
    apply_text_modes(&video, Some(2));
    apply_text_modes(&video, None);
    assert_eq!(t2.track().unwrap().mode(), web_sys::TextTrackMode::Disabled);
    video.remove();
}

#[wasm_bindgen_test]
fn apply_text_modes_with_bitmap_index_disables_text_tracks() {
    // A burn-in selection has no <track> element; every text track goes off.
    let video = make_video();
    let t2 = add_track(&video, 2);
    apply_text_modes(&video, Some(2));
    apply_text_modes(&video, Some(0));
    assert_eq!(t2.track().unwrap().mode(), web_sys::TextTrackMode::Disabled);
    video.remove();
}

#[wasm_bindgen_test]
fn attach_source_prefers_hlsjs_and_passes_start_position() {
    // hls.js must win over native HLS support and receive the resume point
    // as startPosition config — a post-attach seek races the player's own
    // start logic (and Chromium's native HLS clamps early seeks to 0).
    js_sys::eval(
        r#"
        window.__hlsCfg = undefined;
        window.Hls = class {
            constructor(cfg) { window.__hlsCfg = cfg; }
            static isSupported() { return true; }
            loadSource(u) { this.url = u; }
            attachMedia(v) {}
            destroy() {}
        };
        "#,
    )
    .unwrap();
    let video = make_video();
    let handle = attach_source(&video, "http://host/master.m3u8", Some(600.5));
    assert!(handle.is_hls(), "hls.js must be preferred when present");
    let start = js_sys::eval("window.__hlsCfg.startPosition").unwrap();
    assert_eq!(start.as_f64(), Some(600.5));
    js_sys::eval("delete window.Hls; delete window.__hlsCfg;").unwrap();
    video.remove();
}

#[wasm_bindgen_test]
fn detach_clears_video_src_and_aborts_load() {
    let video = make_video();
    let handle = attach_source(&video, "http://example.com/video.mp4", None);
    handle.detach(Some(&video));
    assert_eq!(video.get_attribute("src"), None);
    video.remove();
}

// --- Playback hiccup measurement ---

use home_player_web::player::dropped_since;

#[wasm_bindgen_test]
fn dropped_since_reports_the_deltas() {
    assert_eq!(dropped_since((2, 100), (5, 220)), (3, 120));
}

#[wasm_bindgen_test]
fn dropped_since_reports_now_after_a_counter_reset() {
    // A new media element or source restarts the counters from zero.
    assert_eq!(dropped_since((9, 500), (1, 40)), (1, 40));
    // Either counter dropping means a reset; both are taken as-is.
    assert_eq!(dropped_since((0, 500), (4, 40)), (4, 40));
}
