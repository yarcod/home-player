use home_player_web::model::{ActionType, Row};
use home_player_web::nav::Focus;
use home_player_web::{focus_grid, focused_item, selected_action};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn rows() -> Vec<Row> {
    serde_json::from_str(r#"[
      {"id":"continue-watching","title":"C","card_style":"landscape-inset","priority":10,
       "items":[
         {"id":"a","title":"A","type":"movie","progress":0.3,"action":{"type":"url","value":"u1"}},
         {"id":"b","title":"B","type":"movie","action":{"type":"exec","value":"firefox"}}
       ]},
      {"id":"apps","title":"Apps","card_style":"poster","priority":80,
       "items":[{"id":"c","title":"C","type":"app","action":{"type":"exec","value":"kate"}}]}
    ]"#).unwrap()
}

#[wasm_bindgen_test]
fn grid_reflects_row_lengths() {
    let g = focus_grid(&rows());
    // row 0 has 2 items, row 1 has 1 item
    let f = Focus { row: 0, col: 1, on_hero: false };
    // moving right clamps at col 1 (len 2 -> max 1)
    assert_eq!(home_player_web::nav::move_focus(&g, f, home_player_web::nav::Direction::Right).col, 1);
}

#[wasm_bindgen_test]
fn selected_action_for_focused_card() {
    let f = Focus { row: 0, col: 1, on_hero: false };
    let a = selected_action(&rows(), f).unwrap();
    assert_eq!(a.action_type, ActionType::Exec);
    assert_eq!(a.value, "firefox");
}

#[wasm_bindgen_test]
fn selected_action_on_hero_uses_hero_item() {
    let f = Focus { row: 0, col: 0, on_hero: true };
    // hero selection -> continue-watching in-progress item "a"
    let a = selected_action(&rows(), f).unwrap();
    assert_eq!(a.value, "u1");
}

#[wasm_bindgen_test]
fn focused_item_returns_card_under_focus() {
    // Used by Info (spec R7) to know which item's overlay to open.
    let f = Focus { row: 0, col: 1, on_hero: false };
    assert_eq!(focused_item(&rows(), f).unwrap().id, "b");
}

#[wasm_bindgen_test]
fn focused_item_on_hero_returns_hero_item() {
    let f = Focus { row: 0, col: 0, on_hero: true };
    assert_eq!(focused_item(&rows(), f).unwrap().id, "a");
}
