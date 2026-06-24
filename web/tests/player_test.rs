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
