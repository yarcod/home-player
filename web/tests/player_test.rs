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
    );
    assert_eq!(
        url,
        "http://127.0.0.1:9600/play/jellyfin/abc?video_codecs=hevc,h264&audio_codecs=aac,mp3"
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
    let handle = attach_source(&video, "http://example.com/video.mp4");
    assert!(!handle.is_hls());
    assert_eq!(video.src(), "http://example.com/video.mp4");
    video.remove();
}

#[wasm_bindgen_test]
fn detach_clears_video_src_and_aborts_load() {
    let video = make_video();
    let handle = attach_source(&video, "http://example.com/video.mp4");
    handle.detach(Some(&video));
    assert_eq!(video.get_attribute("src"), None);
    video.remove();
}
