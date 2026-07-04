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

#[wasm_bindgen_test]
fn play_resolution_parses_subtitle_tracks() {
    use home_player_web::api::PlayResolution;
    let json = r#"{
        "url": "/stream/x.m3u8",
        "play_method": "hls",
        "subtitles": [
            {"index": 2, "language": "eng", "title": "English", "codec": "subrip",
             "is_text": true, "url": "/stream/jellyfin/Videos/abc/ms9/Subtitles/2/Stream.vtt"},
            {"index": 3, "language": null, "title": "Undefined - DVDSUB", "codec": "DVDSUB",
             "is_text": false, "url": null}
        ]
    }"#;
    let res: PlayResolution = serde_json::from_str(json).unwrap();
    assert_eq!(res.subtitles.len(), 2);
    let text = &res.subtitles[0];
    assert_eq!(text.index, 2);
    assert_eq!(text.language.as_deref(), Some("eng"));
    assert_eq!(text.title.as_deref(), Some("English"));
    assert!(text.is_text);
    assert_eq!(
        text.url.as_deref(),
        Some("/stream/jellyfin/Videos/abc/ms9/Subtitles/2/Stream.vtt")
    );
    let bitmap = &res.subtitles[1];
    assert_eq!(bitmap.index, 3);
    assert!(!bitmap.is_text);
    assert!(bitmap.url.is_none());
}

#[wasm_bindgen_test]
fn play_resolution_without_subtitles_defaults_to_empty() {
    use home_player_web::api::PlayResolution;
    let json = r#"{"url": "/stream/x.mp4", "play_method": "direct"}"#;
    let res: PlayResolution = serde_json::from_str(json).unwrap();
    assert!(res.subtitles.is_empty());
}

#[wasm_bindgen_test]
fn play_resolution_parses_audio_tracks_and_active_index() {
    use home_player_web::api::PlayResolution;
    let json = r#"{
        "url": "/stream/x.m3u8",
        "play_method": "hls",
        "audio_tracks": [
            {"index": 1, "language": "eng", "title": "English - Dolby Digital+ - 5.1",
             "channels": 6, "codec": "eac3"},
            {"index": 2, "language": null, "title": null, "channels": null, "codec": null}
        ],
        "audio_stream_index": 1
    }"#;
    let res: PlayResolution = serde_json::from_str(json).unwrap();
    assert_eq!(res.audio_tracks.len(), 2);
    let first = &res.audio_tracks[0];
    assert_eq!(first.index, 1);
    assert_eq!(first.language.as_deref(), Some("eng"));
    assert_eq!(first.title.as_deref(), Some("English - Dolby Digital+ - 5.1"));
    assert_eq!(first.channels, Some(6));
    assert_eq!(first.codec.as_deref(), Some("eac3"));
    let bare = &res.audio_tracks[1];
    assert_eq!(bare.index, 2);
    assert!(bare.language.is_none() && bare.title.is_none());
    assert_eq!(res.audio_stream_index, Some(1));
}

#[wasm_bindgen_test]
fn play_resolution_without_audio_tracks_defaults_to_empty() {
    use home_player_web::api::PlayResolution;
    let json = r#"{"url": "/stream/x.mp4", "play_method": "direct"}"#;
    let res: PlayResolution = serde_json::from_str(json).unwrap();
    assert!(res.audio_tracks.is_empty());
    assert!(res.audio_stream_index.is_none());
}
