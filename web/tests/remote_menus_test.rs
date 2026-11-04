//! The remote's ≡ key, the Home Assistant screen and the overlay window's menus.

use home_player_web::api::HaEntity;
use home_player_web::components::context_menu::{offers_info, primary_label};
use home_player_web::components::home_assistant::{replace_entity, state_label};
use home_player_web::components::system_overlay::{overlay_input, OverlayInput, OverlayMode};
use home_player_web::dom_nav::grid_index;
use home_player_web::model::{Action, ActionType, Item, ItemType};
use home_player_web::nav::Direction;
use home_player_web::sections::{Section, SECTIONS};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn item(kind: ItemType) -> Item {
    Item {
        id: "i".into(),
        title: "T".into(),
        subtitle: None,
        item_type: kind,
        image_url: None,
        poster_url: None,
        logo_url: None,
        progress: None,
        metadata: serde_json::Value::Null,
        action: Action { action_type: ActionType::Url, value: "u".into() },
    }
}

fn entity(domain: &str, state: &str, on: Option<bool>) -> HaEntity {
    HaEntity {
        entity_id: format!("{domain}.x"),
        name: "X".into(),
        domain: domain.into(),
        state: state.into(),
        on,
        actionable: true,
        brightness: None,
        unit: None,
    }
}

// --- context menu ---------------------------------------------------------------

#[wasm_bindgen_test]
fn context_menu_leads_with_what_select_would_do() {
    assert_eq!(primary_label(&item(ItemType::Movie)), "Play");
    assert_eq!(primary_label(&item(ItemType::Episode)), "Play");
    assert_eq!(primary_label(&item(ItemType::Game)), "Play");
    assert_eq!(primary_label(&item(ItemType::Series)), "Open");
    assert_eq!(primary_label(&item(ItemType::App)), "Open");
    assert_eq!(primary_label(&Item::browse_entry()), "Open");
}

#[wasm_bindgen_test]
fn more_info_only_where_it_adds_something() {
    assert!(offers_info(&item(ItemType::Movie)));
    assert!(offers_info(&item(ItemType::Game)));
    // A series opens onto its seasons, which are its details.
    assert!(!offers_info(&item(ItemType::Series)));
    assert!(!offers_info(&Item::browse_entry()));
}

// --- Home Assistant ---------------------------------------------------------------

#[wasm_bindgen_test]
fn home_assistant_sits_with_the_sections_before_settings() {
    let ha = SECTIONS.iter().position(|s| *s == Section::HomeAssistant).unwrap();
    let settings = SECTIONS.iter().position(|s| *s == Section::Settings).unwrap();
    assert_eq!(ha + 1, settings);
    assert_eq!(Section::HomeAssistant.label(), "Home Assistant");
    assert_eq!(Section::HomeAssistant.list_kind(), None);
}

#[wasm_bindgen_test]
fn tile_states_read_plainly() {
    assert_eq!(state_label(&entity("switch", "on", Some(true))), "On");
    assert_eq!(state_label(&entity("switch", "off", Some(false))), "Off");
    let dimmed = HaEntity { brightness: Some(40), ..entity("light", "on", Some(true)) };
    assert_eq!(state_label(&dimmed), "On · 40%");
    assert_eq!(state_label(&entity("scene", "scening", None)), "Run");
    assert_eq!(state_label(&entity("lock", "locked", Some(false))), "Locked");
    assert_eq!(state_label(&entity("cover", "open", Some(true))), "Open");
    assert_eq!(state_label(&entity("media_player", "playing", Some(true))), "Playing");
    let temp = HaEntity { unit: Some("°C".into()), actionable: false, ..entity("sensor", "21.5", None) };
    assert_eq!(state_label(&temp), "21.5 °C");
    assert_eq!(state_label(&entity("sensor", "not_home", None)), "Not home");
}

#[wasm_bindgen_test]
fn a_fresh_state_replaces_only_its_own_tile() {
    let mut list = vec![entity("light", "off", Some(false)), entity("switch", "off", Some(false))];
    replace_entity(&mut list, entity("light", "on", Some(true)));
    assert_eq!(list[0].on, Some(true));
    assert_eq!(list[1].on, Some(false));
}

#[wasm_bindgen_test]
fn grid_moves_by_row_and_stops_at_edges() {
    // 10 tiles, 4 across: rows 0-3, 4-7, 8-9.
    assert_eq!(grid_index(5, 10, 4, Direction::Up), Some(1));
    assert_eq!(grid_index(1, 10, 4, Direction::Up), None);
    assert_eq!(grid_index(1, 10, 4, Direction::Down), Some(5));
    // Down from above the short last row lands on its last tile.
    assert_eq!(grid_index(7, 10, 4, Direction::Down), Some(9));
    assert_eq!(grid_index(9, 10, 4, Direction::Down), None);
    assert_eq!(grid_index(4, 10, 4, Direction::Left), None);
    assert_eq!(grid_index(5, 10, 4, Direction::Left), Some(4));
    assert_eq!(grid_index(3, 10, 4, Direction::Right), None);
    assert_eq!(grid_index(9, 10, 4, Direction::Right), None);
}

// --- overlay window ---------------------------------------------------------------

#[wasm_bindgen_test]
fn overlay_modes_parse() {
    assert_eq!(OverlayMode::from_str("power"), Some(OverlayMode::Power));
    assert_eq!(OverlayMode::from_str("game"), Some(OverlayMode::Game));
    assert_eq!(OverlayMode::from_str("other"), None);
}

#[wasm_bindgen_test]
fn overlay_closes_on_back_and_menu_and_goes_home_on_home() {
    assert_eq!(overlay_input(Direction::Back), Some(OverlayInput::Close));
    assert_eq!(overlay_input(Direction::Menu), Some(OverlayInput::Close));
    assert_eq!(overlay_input(Direction::Home), Some(OverlayInput::Home));
    assert_eq!(overlay_input(Direction::Select), Some(OverlayInput::Activate));
    assert_eq!(overlay_input(Direction::Left), Some(OverlayInput::Step));
    assert_eq!(overlay_input(Direction::PlayPause), None);
}
