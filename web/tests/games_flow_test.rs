use home_player_web::api::{parse_launch_error, LaunchError};
use home_player_web::dom_nav::next_index;
use home_player_web::model::InstallJob;
use home_player_web::nav::Direction;
use home_player_web::stream_events::{parse_stream_event, StreamEvent};
use wasm_bindgen::JsValue;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn focus_stops_at_the_ends_instead_of_wrapping() {
    assert_eq!(next_index(None, 3, Direction::Down), Some(0));
    assert_eq!(next_index(Some(0), 3, Direction::Right), Some(1));
    assert_eq!(next_index(Some(2), 3, Direction::Right), Some(2));
    assert_eq!(next_index(Some(0), 3, Direction::Up), Some(0));
    assert_eq!(next_index(None, 0, Direction::Down), None);
}

#[wasm_bindgen_test]
fn something_running_is_told_apart_from_other_errors() {
    let body = r#"{"detail":{"code":"app_running","running_item_id":"gamesync:1","running_title":"Portal"}}"#;
    assert_eq!(
        parse_launch_error(409, body),
        LaunchError::AppRunning { item_id: Some("gamesync:1".into()), title: Some("Portal".into()) }
    );
    let unknown = r#"{"detail":{"code":"app_running","running_item_id":null,"running_title":null}}"#;
    assert_eq!(parse_launch_error(409, unknown), LaunchError::AppRunning { item_id: None, title: None });
}

#[wasm_bindgen_test]
fn other_errors_keep_their_message() {
    let message = r#"{"detail":{"code":"install_running","message":"A game is downloading."}}"#;
    assert_eq!(parse_launch_error(409, message), LaunchError::Other("A game is downloading.".into()));
    assert_eq!(parse_launch_error(404, r#"{"detail":"unknown game"}"#), LaunchError::Other("unknown game".into()));
    assert_eq!(parse_launch_error(500, "nope"), LaunchError::Other("the server answered 500".into()));
}

fn event(json: &str) -> JsValue {
    js_sys::JSON::parse(json).unwrap()
}

#[wasm_bindgen_test]
fn stream_events_are_read() {
    assert_eq!(parse_stream_event(&event(r#"{"event":"started"}"#)), Some(StreamEvent::Started));
    assert_eq!(
        parse_stream_event(&event(r#"{"event":"ended","code":0,"started":true}"#)),
        Some(StreamEvent::Ended { clean: true, started: true })
    );
    assert_eq!(
        parse_stream_event(&event(r#"{"event":"ended","code":null,"started":false}"#)),
        Some(StreamEvent::Ended { clean: false, started: false })
    );
    assert_eq!(parse_stream_event(&event(r#"{"event":"other"}"#)), None);
}

#[wasm_bindgen_test]
fn jobs_are_cancellable_unless_they_say_otherwise() {
    let old: InstallJob = serde_json::from_str(r#"{"job_id":"j","game_id":"epic-1","state":"queued"}"#).unwrap();
    assert!(old.cancellable);
    let steam: InstallJob =
        serde_json::from_str(r#"{"job_id":"j","game_id":"steam-1","state":"downloading","cancellable":false}"#).unwrap();
    assert!(!steam.cancellable);
}

#[wasm_bindgen_test]
fn a_store_page_is_named_for_the_store() {
    use home_player_web::components::browse::heading;
    assert_eq!(heading(false, "steam"), "Steam library");
    assert_eq!(heading(false, "epic"), "Epic library");
    assert_eq!(heading(false, ""), "Your library");
    assert_eq!(heading(true, "steam"), "Requests");
}
