use home_player_web::model::{Action, ActionType, CardStyle, ItemType, Row};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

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
