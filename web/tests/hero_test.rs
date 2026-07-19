use home_player_web::hero::select_hero;
use home_player_web::model::Row;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn rows_from(json: &str) -> Vec<Row> {
    serde_json::from_str(json).unwrap()
}

const ITEM: &str = r#"{"id":"X","title":"T","type":"episode","action":{"type":"url","value":"u"}}"#;

const GAME_ELIGIBLE: &str = r#"{"id":"gamesync:steam-1","title":"Elden Ring","type":"game",
  "image_url":"/proxy/gamesync/backdrops/steam-1.jpg","logo_url":"/proxy/gamesync/logos/steam-1.png",
  "metadata":{"state":"installed","has_backdrop":true},
  "action":{"type":"details","value":"gamesync:steam-1"}}"#;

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

#[wasm_bindgen_test]
fn tier2_beats_tier3() {
    // Tier 2: continue-watching item with progress in (0,1)
    // Tier 3: up-next first item (no binge flag)
    // Tier 2 should win
    let json = format!(r#"[
      {{"id":"continue-watching","title":"C","card_style":"landscape-inset","priority":10,
        "items":[{{"id":"cw-progress","title":"CW","type":"movie","progress":0.5,"action":{{"type":"url","value":"u"}}}}]}},
      {{"id":"up-next","title":"U","card_style":"landscape-inset","priority":20,
        "items":[{{"id":"upnext-no-binge","title":"UN","type":"episode","action":{{"type":"url","value":"u"}}}}]}}
    ]"#);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "cw-progress", "Tier 2 (continue-watching) should beat Tier 3 (up-next)");
}

#[wasm_bindgen_test]
fn tier3_beats_tier4() {
    // Tier 3: up-next first item (no binge flag)
    // Tier 4: recently-added row first item
    // Tier 3 should win (no Tier 1/2 candidates)
    let json = format!(r#"[
      {{"id":"up-next","title":"U","card_style":"landscape-inset","priority":20,
        "items":[{{"id":"upnext-first","title":"UN","type":"episode","action":{{"type":"url","value":"u"}}}}]}},
      {{"id":"recently-added-shows","title":"R","card_style":"poster","priority":30,
        "items":[{{"id":"recent-first","title":"RF","type":"movie","action":{{"type":"url","value":"u"}}}}]}}
    ]"#);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "upnext-first", "Tier 3 (up-next) should beat Tier 4 (recently-added)");
}

#[wasm_bindgen_test]
fn tier4_recently_added_beats_game() {
    let json = format!(r#"[
      {{"id":"recently-added-movies","title":"R","card_style":"poster","priority":30,"items":[{}]}},
      {{"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[{}]}}
    ]"#, ITEM, GAME_ELIGIBLE);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "X");
}

#[wasm_bindgen_test]
fn game_with_backdrop_and_logo_beats_favorites() {
    let json = format!(r#"[
      {{"id":"favorites","title":"F","card_style":"landscape-inset","priority":1,"items":[{}]}},
      {{"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[{}]}}
    ]"#, ITEM, GAME_ELIGIBLE);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "gamesync:steam-1");
}

#[wasm_bindgen_test]
fn game_without_real_backdrop_never_heroes() {
    // has_backdrop:false means image_url is a letterboxing 600x900 cover fallback.
    let json = r#"[
      {"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[
        {"id":"g-cover-only","title":"C","type":"game",
         "image_url":"/proxy/gamesync/covers/c.jpg","logo_url":"/proxy/gamesync/logos/c.png",
         "metadata":{"state":"installed","has_backdrop":false},
         "action":{"type":"details","value":"g-cover-only"}}]}
    ]"#;
    let rows = rows_from(json);
    assert!(select_hero(&rows).is_none());
}

#[wasm_bindgen_test]
fn game_without_logo_never_heroes() {
    let json = r#"[
      {"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[
        {"id":"g-no-logo","title":"N","type":"game",
         "image_url":"/proxy/gamesync/backdrops/n.jpg",
         "metadata":{"state":"installed","has_backdrop":true},
         "action":{"type":"details","value":"g-no-logo"}}]}
    ]"#;
    let rows = rows_from(json);
    assert!(select_hero(&rows).is_none());
}

#[wasm_bindgen_test]
fn uninstalled_game_never_heroes() {
    let json = r#"[
      {"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[
        {"id":"g-uninstalled","title":"U","type":"game",
         "image_url":"/proxy/gamesync/backdrops/u.jpg","logo_url":"/proxy/gamesync/logos/u.png",
         "metadata":{"state":"not_installed","has_backdrop":true},
         "action":{"type":"details","value":"g-uninstalled"}}]}
    ]"#;
    let rows = rows_from(json);
    assert!(select_hero(&rows).is_none());
}

#[wasm_bindgen_test]
fn first_eligible_game_wins_within_row() {
    // Row order is recently-installed-first from the backend; skip ineligible leaders.
    let json = format!(r#"[
      {{"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[
        {{"id":"g-cover-only","title":"C","type":"game",
         "image_url":"/proxy/gamesync/covers/c.jpg","logo_url":"/proxy/gamesync/logos/c.png",
         "metadata":{{"state":"installed","has_backdrop":false}},
         "action":{{"type":"details","value":"g-cover-only"}}}},
        {}]}}
    ]"#, GAME_ELIGIBLE);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "gamesync:steam-1");
}
