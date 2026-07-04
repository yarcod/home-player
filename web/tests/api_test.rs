use home_player_web::api::build_request_headers;
use home_player_web::config::Capability;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn header_name_and_value_are_correct() {
    let (name, value) = build_request_headers(&[Capability::PlayVideo, Capability::Exec]);
    assert_eq!(name, "X-Client-Capabilities");
    assert_eq!(value, "play_video,exec");
}

#[wasm_bindgen_test]
fn play_resolution_deserializes_backend_response() {
    use home_player_web::api::PlayResolution;
    let json = r#"{"url": "/stream/jellyfin/videos/abc/master.m3u8?x=1", "play_method": "hls"}"#;
    let res: PlayResolution = serde_json::from_str(json).unwrap();
    assert_eq!(res.url, "/stream/jellyfin/videos/abc/master.m3u8?x=1");
    assert_eq!(res.play_method, "hls");
}

#[wasm_bindgen_test]
fn play_resolution_parses_session_context() {
    use home_player_web::api::PlayResolution;
    let json = r#"{
        "url": "/stream/jellyfin/videos/abc/master.m3u8",
        "play_method": "hls",
        "session": {
            "play_session_id": "ps1",
            "media_source_id": "ms9",
            "runtime_ticks": 33000000000,
            "resume_ticks": 1230000000,
            "report_url": "/play/jellyfin/abc/report"
        }
    }"#;
    let res: PlayResolution = serde_json::from_str(json).unwrap();
    let session = res.session.unwrap();
    assert_eq!(session.play_session_id, "ps1");
    assert_eq!(session.media_source_id, "ms9");
    assert_eq!(session.runtime_ticks, Some(33000000000));
    assert_eq!(session.resume_ticks, Some(1230000000));
    assert_eq!(session.report_url, "/play/jellyfin/abc/report");
}

#[wasm_bindgen_test]
fn play_resolution_without_session_still_parses() {
    use home_player_web::api::PlayResolution;
    let json = r#"{"url": "/stream/x.mp4", "play_method": "direct"}"#;
    let res: PlayResolution = serde_json::from_str(json).unwrap();
    assert!(res.session.is_none());
}
