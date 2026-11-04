use home_player_web::model::Row;
use home_player_web::sections::{section_rows, Section};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn rows() -> Vec<Row> {
    let item = |id: &str, kind: &str| {
        format!(r#"{{"id":"{id}","title":"{id}","type":"{kind}","action":{{"type":"url","value":"u"}}}}"#)
    };
    let row = |id: &str, items: Vec<String>| {
        format!(r#"{{"id":"{id}","title":"T","card_style":"poster","priority":1,"items":[{}]}}"#, items.join(","))
    };
    let json = [
        row("continue-watching", vec![item("m1", "movie"), item("e1", "episode")]),
        row("up-next", vec![item("e2", "episode")]),
        row("recently-added-movies", vec![item("m2", "movie")]),
        row("recently-added-episodes", vec![item("e3", "episode")]),
        row("games", vec![item("g1", "game"), item("browse:library", "game")]),
        row("upcoming-movies", vec![item("u1", "upcoming")]),
        row("upcoming-episodes", vec![item("u2", "upcoming")]),
        row("apps", vec![item("a1", "app")]),
        row("genre:drama", vec![item("m3", "movie"), item("s1", "series")]),
    ]
    .join(",");
    serde_json::from_str(&format!("[{json}]")).unwrap()
}

fn shape(section: Section) -> Vec<(String, Vec<String>)> {
    section_rows(&rows(), section)
        .into_iter()
        .map(|r| (r.id, r.items.into_iter().map(|i| i.id).collect()))
        .collect()
}

fn row_ids(section: Section) -> Vec<String> {
    shape(section).into_iter().map(|(id, _)| id).collect()
}

#[wasm_bindgen_test]
fn home_shows_everything_but_apps() {
    let ids = row_ids(Section::Home);
    assert!(!ids.contains(&"apps".to_string()));
    assert_eq!(ids.len(), rows().len() - 1);
}

#[wasm_bindgen_test]
fn apps_have_their_own_section() {
    assert_eq!(row_ids(Section::Apps), ["apps"]);
}

#[wasm_bindgen_test]
fn movies_holds_only_movies() {
    let shown = shape(Section::Movies);
    assert_eq!(shown[0], ("continue-watching".to_string(), vec!["m1".to_string()]));
    assert!(shown.iter().any(|(id, items)| id == "genre:drama" && items == &["m3"]));
    assert!(!shown.iter().any(|(id, _)| id == "up-next" || id == "upcoming-episodes"));
}

#[wasm_bindgen_test]
fn tv_holds_only_series() {
    let shown = shape(Section::Tv);
    assert_eq!(shown[0], ("continue-watching".to_string(), vec!["e1".to_string()]));
    assert!(shown.iter().any(|(id, items)| id == "genre:drama" && items == &["s1"]));
    assert!(!shown.iter().any(|(id, _)| id == "recently-added-movies"));
}

#[wasm_bindgen_test]
fn the_way_to_the_whole_list_comes_first_in_its_row() {
    let movies = shape(Section::Movies);
    let (_, recent) = movies.iter().find(|(id, _)| id == "recently-added-movies").unwrap();
    assert_eq!(recent[0], "browse:library:movie");
    let tv = shape(Section::Tv);
    let (_, recent) = tv.iter().find(|(id, _)| id == "recently-added-episodes").unwrap();
    assert_eq!(recent[0], "browse:library:series");
}

#[wasm_bindgen_test]
fn the_whole_list_is_reachable_with_nothing_recent() {
    let shown = section_rows(&[], Section::Movies);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].items[0].library_kind(), Some("movie"));
}

#[wasm_bindgen_test]
fn the_game_library_comes_first_in_the_games_section() {
    let shown = section_rows(&rows(), Section::Games);
    assert_eq!(shown[0].items[0].id, "browse:library");
}

#[wasm_bindgen_test]
fn a_row_left_with_nothing_is_dropped() {
    let only_episodes: Vec<Row> = rows().into_iter().filter(|r| r.id == "up-next").collect();
    let shown = section_rows(&only_episodes, Section::Games);
    assert!(shown.is_empty());
}
