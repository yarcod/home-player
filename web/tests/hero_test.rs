use home_player_web::hero::select_hero;
use home_player_web::model::Row;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn rows_from(json: &str) -> Vec<Row> {
    serde_json::from_str(json).unwrap()
}

const ITEM: &str = r#"{"id":"X","title":"T","type":"episode","action":{"type":"url","value":"u"}}"#;

#[wasm_bindgen_test]
fn priority1_binge_wins() {
    let json = format!(r#"[
      {{"id":"continue-watching","title":"C","card_style":"landscape-inset","priority":10,
        "items":[{{"id":"cw","title":"CW","type":"movie","progress":0.5,"action":{{"type":"url","value":"u"}}}}]}},
      {{"id":"up-next","title":"U","card_style":"landscape-inset","priority":20,
        "items":[{{"id":"binge","title":"B","type":"episode","metadata":{{"binge":true}},"action":{{"type":"url","value":"u"}}}}]}}
    ]"#);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "binge");
}

#[wasm_bindgen_test]
fn priority2_in_progress_when_no_binge() {
    let json = format!(r#"[
      {{"id":"continue-watching","title":"C","card_style":"landscape-inset","priority":10,
        "items":[{{"id":"cw","title":"CW","type":"movie","progress":0.5,"action":{{"type":"url","value":"u"}}}}]}},
      {{"id":"up-next","title":"U","card_style":"landscape-inset","priority":20,
        "items":[{}]}}
    ]"#, ITEM);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "cw");
}

#[wasm_bindgen_test]
fn priority3_up_next_when_nothing_in_progress() {
    let json = format!(r#"[
      {{"id":"up-next","title":"U","card_style":"landscape-inset","priority":20,"items":[{}]}}
    ]"#, ITEM);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "X");
}

#[wasm_bindgen_test]
fn priority4_recently_added_fallback() {
    let json = format!(r#"[
      {{"id":"recently-added-movies","title":"R","card_style":"poster","priority":30,"items":[{}]}}
    ]"#, ITEM);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "X");
}

#[wasm_bindgen_test]
fn priority5_favorites_when_empty_library() {
    let json = format!(r#"[
      {{"id":"favorites","title":"F","card_style":"landscape-inset","priority":1,"items":[{}]}}
    ]"#, ITEM);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "X");
}

#[wasm_bindgen_test]
fn none_when_no_candidates() {
    let rows: Vec<Row> = vec![];
    assert!(select_hero(&rows).is_none());
}
