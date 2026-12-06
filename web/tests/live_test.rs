use home_player_web::live::{is_refetch_signal, ws_url, parse_install_job};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn http_base_becomes_ws() {
    assert_eq!(ws_url("http://127.0.0.1:9600"), "ws://127.0.0.1:9600/ws");
}

#[wasm_bindgen_test]
fn https_base_becomes_wss() {
    assert_eq!(ws_url("https://home.example/"), "wss://home.example/ws");
}

#[wasm_bindgen_test]
fn recognizes_rows_updated_signal() {
    // Spec R6: the message is a bare signal with no row payload.
    assert!(is_refetch_signal(r#"{"type":"rows_updated"}"#));
}

#[wasm_bindgen_test]
fn ignores_other_message_types() {
    assert!(!is_refetch_signal(r#"{"type":"ping"}"#));
}

#[wasm_bindgen_test]
fn handles_malformed_input() {
    // Malformed JSON should return false, not panic (panic-freedom on invalid input).
    assert!(!is_refetch_signal("not json at all"));
}

#[wasm_bindgen_test]
fn parse_launch_session_filters_other_messages() {
    use home_player_web::live::parse_launch_session;
    assert!(parse_launch_session(r#"{"type":"rows_updated"}"#).is_none());
    let msg = parse_launch_session(
        r#"{"type":"launch_session","item_id":"g","phase":"allocating","reason":null,"blocked_by":[],"action":null}"#,
    )
    .unwrap();
    assert_eq!(msg.phase, "allocating");
}

#[wasm_bindgen_test]
fn parse_launch_session_handles_malformed_input() {
    use home_player_web::live::parse_launch_session;
    // Malformed JSON should return None, not panic (panic-freedom on invalid input).
    assert!(parse_launch_session("not json").is_none());
}

// --- install_job messages ---------------------------------------------------

#[wasm_bindgen_test]
fn parses_an_install_job_message() {
    let raw = r#"{"type":"install_job","item_id":"gamesync:steam-400","job_id":"j1",
                  "game_id":"steam-400","state":"failed","percent":null,
                  "reason":"Steam login expired"}"#;
    let msg = parse_install_job(raw).expect("parses");
    assert_eq!(msg.item_id, "gamesync:steam-400");
    assert_eq!(msg.job.state, "failed");
    assert_eq!(msg.job.reason.as_deref(), Some("Steam login expired"));
}

#[wasm_bindgen_test]
fn a_launch_session_is_not_an_install_job() {
    let raw = r#"{"type":"launch_session","item_id":"gamesync:steam-400","phase":"ready"}"#;
    assert!(parse_install_job(raw).is_none());
}

#[wasm_bindgen_test]
fn a_refetch_signal_is_not_an_install_job() {
    assert!(parse_install_job(r#"{"type":"rows_updated"}"#).is_none());
}

#[wasm_bindgen_test]
fn malformed_input_is_not_an_install_job() {
    assert!(parse_install_job("not json").is_none());
}

#[wasm_bindgen_test]
fn parse_settings_updated_reads_language() {
    use home_player_web::live::parse_settings_updated;
    assert_eq!(parse_settings_updated(r#"{"type":"settings_updated","language":"en"}"#), Some("en".to_string()));
    assert_eq!(parse_settings_updated(r#"{"type":"rows_updated"}"#), None);
    assert_eq!(parse_settings_updated("nope"), None);
}


#[wasm_bindgen_test]
fn the_downloads_snapshot_parses() {
    let msg = r#"{"type":"downloads","items":{"tmdb:7":{"state":"blocked","percent":100.0,"seconds_left":0,"reason":"Manual Import required."}}}"#;
    let items = home_player_web::live::parse_downloads(msg).expect("a downloads message");
    assert_eq!(items["tmdb:7"].state, "blocked");
    assert!(home_player_web::live::parse_downloads(r#"{"type":"rows_updated"}"#).is_none());
}
