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

#[wasm_bindgen_test]
fn play_resolution_carries_the_frame_rate() {
    use home_player_web::api::PlayResolution;
    let json = r#"{"url": "/stream/x.mp4", "play_method": "direct", "frame_rate": 23.976}"#;
    let res: PlayResolution = serde_json::from_str(json).unwrap();
    assert_eq!(res.frame_rate, Some(23.976));
    let json = r#"{"url": "/stream/x.mp4", "play_method": "direct"}"#;
    let res: PlayResolution = serde_json::from_str(json).unwrap();
    assert_eq!(res.frame_rate, None);
}

// --- catalogue and install --------------------------------------------------

#[wasm_bindgen_test]
fn catalogue_url_carries_paging_and_filters() {
    let url = home_player_web::api::catalogue_url(
        "http://x:9600/",
        Some("steam"),
        Some("por tal"),
        false,
        20,
        40,
    );
    assert!(url.starts_with("http://x:9600/catalogue?"));
    assert!(url.contains("limit=20"));
    assert!(url.contains("offset=40"));
    assert!(url.contains("source=steam"));
    // A query with a space must not corrupt the URL.
    assert!(url.contains("q=por%20tal") || url.contains("q=por+tal"));
}

#[wasm_bindgen_test]
fn catalogue_url_omits_absent_filters() {
    let url = home_player_web::api::catalogue_url("http://x:9600", None, None, false, 60, 0);
    assert!(!url.contains("source="));
    assert!(!url.contains("q="));
    assert!(url.contains("limit=60"));
}

#[wasm_bindgen_test]
fn catalogue_url_asks_for_installed_only_when_filtered_to_it() {
    let filtered = home_player_web::api::catalogue_url("http://b", Some("epic"), None, true, 60, 0);
    assert!(filtered.contains("installed=true"));
    assert!(filtered.contains("source=epic"), "it combines with the store");
    assert!(!home_player_web::api::catalogue_url("http://b", None, None, false, 60, 0).contains("installed"));
}

#[wasm_bindgen_test]
fn catalogue_url_normalizes_a_trailing_slash() {
    let a = home_player_web::api::catalogue_url("http://x:9600/", None, None, false, 1, 0);
    let b = home_player_web::api::catalogue_url("http://x:9600", None, None, false, 1, 0);
    assert_eq!(a, b);
}

#[wasm_bindgen_test]
fn install_urls_are_built_from_the_item_id() {
    assert_eq!(
        home_player_web::api::install_url("http://x:9600", "gamesync:steam-400"),
        "http://x:9600/games/gamesync:steam-400/install"
    );
    assert_eq!(
        home_player_web::api::cancel_install_url("http://x:9600/", "gamesync:steam-400", "j1"),
        "http://x:9600/games/gamesync:steam-400/install/j1"
    );
}

#[wasm_bindgen_test]
fn catalogue_response_deserializes() {
    let raw = r#"{"total":2,"items":[
        {"id":"gamesync:steam-400","title":"Portal","type":"game","metadata":{},
         "action":{"type":"details","value":"x"}}]}"#;
    let page: home_player_web::api::Catalogue = serde_json::from_str(raw).expect("parse");
    assert_eq!(page.total, 2);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].title, "Portal");
}

#[wasm_bindgen_test]
fn catalogue_carries_where_each_letter_starts() {
    let raw = r##"{"total":30,"items":[],"letters":{"#":0,"A":3,"B":21}}"##;
    let page: home_player_web::api::Catalogue = serde_json::from_str(raw).expect("parse");
    assert_eq!(page.letters.get("#"), Some(&0));
    assert_eq!(page.letters.get("B"), Some(&21));
}

#[wasm_bindgen_test]
fn a_list_without_letters_still_parses() {
    // /requests, and /catalogue when empty, don't send them.
    let page: home_player_web::api::Catalogue =
        serde_json::from_str(r#"{"total":0,"items":[]}"#).expect("parse");
    assert!(page.letters.is_empty());
}

#[wasm_bindgen_test]
fn celebrated_url_is_built_off_the_backend_base() {
    use home_player_web::api::celebrated_url;
    assert_eq!(celebrated_url("http://host:9600"), "http://host:9600/upcoming/celebrated");
    // A configured base with a trailing slash must not double it.
    assert_eq!(celebrated_url("http://host:9600/"), "http://host:9600/upcoming/celebrated");
}
