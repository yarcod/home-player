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
fn movies_tv_and_games_open_their_whole_list() {
    assert_eq!(Section::Movies.list_kind(), Some(Some("movie")));
    assert_eq!(Section::Tv.list_kind(), Some(Some("series")));
    assert_eq!(Section::Games.list_kind(), Some(None));
    assert_eq!(Section::Home.list_kind(), None);
    assert_eq!(Section::Settings.list_kind(), None);
}

#[wasm_bindgen_test]
fn a_list_lights_the_rail_entry_that_opens_it() {
    for section in [Section::Movies, Section::Tv, Section::Games] {
        assert_eq!(Section::of_list(section.list_kind().unwrap()), section);
    }
}

#[wasm_bindgen_test]
fn a_row_left_with_nothing_is_dropped() {
    let mut empty = rows();
    empty.iter_mut().for_each(|r| r.items.clear());
    assert!(section_rows(&empty, Section::Home).is_empty());
}
