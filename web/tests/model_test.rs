use home_player_web::model::{Action, ActionType, CardStyle, InstallJobMsg, Item, ItemType, Row};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// An Item carrying the given metadata object, for install-state assertions.
fn item_json(metadata: &str) -> Item {
    let raw = format!(
        r#"{{"id":"gamesync:steam-400","title":"Portal","type":"game",
             "metadata":{metadata},"action":{{"type":"details","value":"x"}}}}"#
    );
    serde_json::from_str(&raw).expect("item parses")
}

#[wasm_bindgen_test]
fn deserializes_a_row_with_resolved_action() {
    let json = r#"{
      "id": "continue-watching",
      "title": "Continue Watching",
      "card_style": "landscape-inset",
      "priority": 10,
      "items": [{
        "id": "jellyfin:movie:abc123",
        "title": "Severance",
        "subtitle": "S2 E7",
        "type": "episode",
        "image_url": "/proxy/jellyfin/Items/abc123/Images/Backdrop",
        "poster_url": "/proxy/jellyfin/Items/abc123/Images/Primary",
        "logo_url": null,
        "progress": 0.45,
        "metadata": {"year": 2025},
        "action": {"type": "url", "value": "https://host/stream.m3u8"}
      }]
    }"#;
    let row: Row = serde_json::from_str(json).unwrap();
    assert_eq!(row.id, "continue-watching");
    assert_eq!(row.card_style, CardStyle::LandscapeInset);
    assert_eq!(row.items.len(), 1);
    let item = &row.items[0];
    assert_eq!(item.item_type, ItemType::Episode);
    assert_eq!(item.progress, Some(0.45));
    assert_eq!(item.action, Action { action_type: ActionType::Url, value: "https://host/stream.m3u8".into() });
}

#[wasm_bindgen_test]
fn deserializes_a_moonlight_action() {
    let a: Action = serde_json::from_str(r#"{"type":"moonlight","value":"app-id-7"}"#).unwrap();
    assert_eq!(a.action_type, ActionType::Moonlight);
}

#[wasm_bindgen_test]
fn deserializes_a_details_action() {
    // Universally-supported action: opens the in-UI detail overlay for the item id.
    let a: Action = serde_json::from_str(r#"{"type":"details","value":"jellyfin:movie:abc123"}"#).unwrap();
    assert_eq!(a.action_type, ActionType::Details);
    assert_eq!(a.value, "jellyfin:movie:abc123");
}

#[wasm_bindgen_test]
fn launch_session_parses() {
    let json = r#"{"type":"launch_session","item_id":"gamesync:7","phase":"pending_confirmation",
        "reason":"blocked by active session on gaming-2","blocked_by":["gaming-2"],"action":null}"#;
    let msg: home_player_web::model::LaunchSession = serde_json::from_str(json).unwrap();
    assert_eq!(msg.phase, "pending_confirmation");
    assert_eq!(msg.blocked_by, vec!["gaming-2"]);
    assert!(msg.action.is_none());
}

#[wasm_bindgen_test]
fn launch_session_ready_carries_action() {
    let json = r#"{"type":"launch_session","item_id":"gamesync:7","phase":"ready",
        "reason":null,"blocked_by":[],"action":{"type":"moonlight","value":"gaming\tElden Ring"}}"#;
    let msg: home_player_web::model::LaunchSession = serde_json::from_str(json).unwrap();
    assert_eq!(msg.phase, "ready");
    assert_eq!(msg.action.unwrap().value, "gaming\tElden Ring");
}

#[wasm_bindgen_test]
fn action_value_roundtrips_with_escapes() {
    // Verify that action values with tab and other escape sequences deserialize correctly.
    let a: Action = serde_json::from_str(r#"{"type":"moonlight","value":"gaming\tElden Ring"}"#).unwrap();
    assert_eq!(a.value, "gaming\tElden Ring");
    assert!(a.value.contains('\t'));
}

#[wasm_bindgen_test]
fn launch_session_with_absent_keys() {
    // Test that reason and action keys being entirely absent (not null) still parse.
    let json = r#"{"type":"launch_session","item_id":"gamesync:7","phase":"ready","blocked_by":[]}"#;
    let msg: home_player_web::model::LaunchSession = serde_json::from_str(json).unwrap();
    assert_eq!(msg.phase, "ready");
    assert_eq!(msg.reason, None);
    assert_eq!(msg.action, None);
}

// --- install state ----------------------------------------------------------

#[wasm_bindgen_test]
fn item_reports_its_install_state() {
    let item = item_json(r#"{"state":"not_installed","source":"steam"}"#);
    assert_eq!(item.install_state(), Some("not_installed"));
    assert_eq!(item.source(), Some("steam"));
}

#[wasm_bindgen_test]
fn item_without_state_metadata_has_none() {
    let item = item_json("{}");
    assert_eq!(item.install_state(), None);
    assert!(!item.is_installable());
}

#[wasm_bindgen_test]
fn a_not_installed_game_is_installable() {
    assert!(item_json(r#"{"state":"not_installed","source":"steam"}"#).is_installable());
}

#[wasm_bindgen_test]
fn an_installed_game_is_not_installable() {
    assert!(!item_json(r#"{"state":"installed"}"#).is_installable());
}

#[wasm_bindgen_test]
fn a_game_with_a_job_in_flight_is_not_installable() {
    // Guards against a second Install press queueing a duplicate.
    let item = item_json(
        r#"{"state":"not_installed","install":{"job_id":"j1","game_id":"steam-400",
            "state":"downloading","percent":42.5}}"#,
    );
    assert!(!item.is_installable());
}

#[wasm_bindgen_test]
fn install_job_is_parsed_from_metadata() {
    let item = item_json(
        r#"{"state":"not_installed","install":{"job_id":"j1","game_id":"steam-400",
            "state":"downloading","percent":42.5,"bytes_done":1,"bytes_total":2,
            "eta":"00:02:00","reason":null}}"#,
    );
    let job = item.install_job().expect("job");
    assert_eq!(job.job_id, "j1");
    assert_eq!(job.state, "downloading");
    assert_eq!(job.percent, Some(42.5));
    assert_eq!(job.eta.as_deref(), Some("00:02:00"));
}

#[wasm_bindgen_test]
fn absent_install_key_yields_no_job() {
    assert!(item_json(r#"{"state":"installed"}"#).install_job().is_none());
}

#[wasm_bindgen_test]
fn install_job_tolerates_a_minimal_payload() {
    // Everything but job_id/game_id/state is optional on the wire.
    let item = item_json(
        r#"{"install":{"job_id":"j1","game_id":"g","state":"queued"}}"#,
    );
    let job = item.install_job().expect("job");
    assert_eq!(job.percent, None);
    assert_eq!(job.reason, None);
}

#[wasm_bindgen_test]
fn install_job_message_deserializes_from_the_websocket_shape() {
    let raw = r#"{"type":"install_job","item_id":"gamesync:steam-400","job_id":"j1",
                  "game_id":"steam-400","state":"downloading","percent":10.0,
                  "bytes_done":1,"bytes_total":2,"eta":null,"reason":null}"#;
    let msg: InstallJobMsg = serde_json::from_str(raw).expect("parse");
    assert_eq!(msg.msg_type, "install_job");
    assert_eq!(msg.item_id, "gamesync:steam-400");
    assert_eq!(msg.job.state, "downloading");
}

#[wasm_bindgen_test]
fn with_install_job_grafts_a_terminal_job_onto_an_item() {
    // GET /games reports running jobs only, so a failure reaches the client
    // over the WebSocket and has to be merged in before rendering.
    let item = item_json(r#"{"state":"not_installed","source":"steam"}"#);
    assert!(item.install_job().is_none());

    let raw = r#"{"job_id":"j1","game_id":"steam-400","state":"failed",
                  "reason":"Steam login expired"}"#;
    let job: home_player_web::model::InstallJob = serde_json::from_str(raw).unwrap();
    let merged = item.with_install_job(&job);

    let got = merged.install_job().expect("job");
    assert_eq!(got.state, "failed");
    assert_eq!(got.reason.as_deref(), Some("Steam login expired"));
    // Existing metadata survives the graft.
    assert_eq!(merged.source(), Some("steam"));
}

#[wasm_bindgen_test]
fn a_game_with_no_installer_offers_no_install() {
    for source in ["local", "port", "retroarch", "gog"] {
        let meta = format!(r#"{{"state":"not_installed","source":"{source}"}}"#);
        assert!(!item_json(&meta).is_installable(), "{source}");
    }
}

#[wasm_bindgen_test]
fn a_terminal_job_leaves_the_game_installable_again() {
    // A failed install must not permanently disable the Install button.
    let raw = r#"{"job_id":"j1","game_id":"g","state":"failed"}"#;
    let job: home_player_web::model::InstallJob = serde_json::from_str(raw).unwrap();
    let item = item_json(r#"{"state":"not_installed","source":"steam"}"#).with_install_job(&job);
    assert!(item.is_installable());
}

#[wasm_bindgen_test]
fn a_running_job_still_blocks_a_second_install() {
    let raw = r#"{"job_id":"j1","game_id":"g","state":"downloading"}"#;
    let job: home_player_web::model::InstallJob = serde_json::from_str(raw).unwrap();
    let item = item_json(r#"{"state":"not_installed","source":"steam"}"#).with_install_job(&job);
    assert!(!item.is_installable());
}

// --- arrival celebration ----------------------------------------------------

#[wasm_bindgen_test]
fn arrival_key_is_the_id_to_report() {
    let it = item_json(r#"{"arrival":"celebrate","arrival_key":"tmdb:1315772"}"#);
    assert_eq!(it.arrival_key(), Some("tmdb:1315772"));
}

#[wasm_bindgen_test]
fn an_untagged_item_has_no_arrival_key() {
    assert_eq!(item_json(r#"{"arrival_key":"tmdb:7"}"#).arrival_key(), None);
}

#[wasm_bindgen_test]
fn a_tagged_item_without_a_key_is_not_celebrated() {
    // Nothing to report back means the send-off could never be retired.
    assert_eq!(item_json(r#"{"arrival":"celebrate"}"#).arrival_key(), None);
}
