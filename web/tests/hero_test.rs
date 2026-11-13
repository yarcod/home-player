use home_player_web::hero::{
    carousel_settled, clock, hero_facts, pointer_edge, rating_label, select_slides, select_slides_at, step_slide, wall_art, Fact,
    RECENT_DAYS,
    MAX_SLIDES, SETTLE_ROUNDS,
};
use home_player_web::model::{Item, Row};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn item(id: &str, extra: &str) -> String {
    format!(
        r#"{{"id":"{id}","title":"{id}","type":"movie","image_url":"/art/{id}.jpg",
             "action":{{"type":"url","value":"u"}}{extra}}}"#
    )
}

fn row(id: &str, items: &[String]) -> String {
    format!(
        r#"{{"id":"{id}","title":"T","card_style":"poster","priority":1,"items":[{}]}}"#,
        items.join(",")
    )
}

fn slides(rows: &[String]) -> Vec<String> {
    let parsed: Vec<Row> = serde_json::from_str(&format!("[{}]", rows.join(","))).unwrap();
    select_slides(&parsed).into_iter().map(|i| i.id).collect()
}

const IN_PROGRESS: &str = r#","progress":0.5"#;
const BINGE: &str = r#","metadata":{"binge":true}"#;
const GAME: &str = r#","logo_url":"/l.png","metadata":{"state":"installed","has_backdrop":true}"#;

#[wasm_bindgen_test]
fn no_rows_means_no_slides() {
    home_player_web::i18n::set_language("en");
    assert!(slides(&[]).is_empty());
}

#[wasm_bindgen_test]
fn a_binge_comes_first() {
    home_player_web::i18n::set_language("en");
    let found = slides(&[
        row("continue-watching", &[item("cw", IN_PROGRESS)]),
        row("up-next", &[item("binge", BINGE)]),
    ]);
    assert_eq!(found[0], "binge");
}

#[wasm_bindgen_test]
fn carrying_on_comes_before_what_is_new() {
    home_player_web::i18n::set_language("en");
    let found = slides(&[
        row("recently-added-movies", &[item("new", "")]),
        row("continue-watching", &[item("cw", IN_PROGRESS)]),
    ]);
    assert_eq!(found, ["cw", "new"]);
}

#[wasm_bindgen_test]
fn kinds_take_turns_so_one_row_cannot_fill_the_carousel() {
    home_player_web::i18n::set_language("en");
    let found = slides(&[
        row("continue-watching", &[item("cw1", IN_PROGRESS), item("cw2", IN_PROGRESS), item("cw3", IN_PROGRESS)]),
        row("recently-added-movies", &[item("new1", ""), item("new2", "")]),
        row("games", &[item("game1", GAME)]),
    ]);
    assert_eq!(found, ["cw1", "new1", "game1", "cw2", "new2", "cw3"]);
}

#[wasm_bindgen_test]
fn recent_titles_with_logos_go_first() {
    home_player_web::i18n::set_language("en");
    let found = slides(&[row(
        "recently-added-movies",
        &[item("plain", ""), item("logo", r#","logo_url":"/l.png""#)],
    )]);
    assert_eq!(found, ["logo", "plain"]);
}

#[wasm_bindgen_test]
fn the_carousel_is_capped() {
    home_player_web::i18n::set_language("en");
    let many: Vec<String> = (0..20).map(|n| item(&format!("n{n}"), "")).collect();
    assert_eq!(slides(&[row("recently-added-movies", &many)]).len(), MAX_SLIDES);
}

#[wasm_bindgen_test]
fn a_series_appears_once() {
    home_player_web::i18n::set_language("en");
    let episode = |id: &str| {
        format!(
            r#"{{"id":"{id}","title":"Severance","type":"episode","image_url":"/a.jpg",
                 "action":{{"type":"url","value":"u"}}}}"#
        )
    };
    let found = slides(&[row("up-next", &[episode("e1"), episode("e2")])]);
    assert_eq!(found, ["e1"]);
}

#[wasm_bindgen_test]
fn a_title_with_no_art_is_never_a_slide() {
    home_player_web::i18n::set_language("en");
    let bare = r#"{"id":"bare","title":"B","type":"movie","action":{"type":"url","value":"u"}}"#;
    assert!(slides(&[row("recently-added-movies", &[bare.to_string()])]).is_empty());
}

#[wasm_bindgen_test]
fn only_installed_games_with_a_real_backdrop_and_a_logo_qualify() {
    home_player_web::i18n::set_language("en");
    // has_backdrop:false means image_url is a letterboxing 600x900 cover fallback.
    let cover_only = item("cover", r#","logo_url":"/l.png","metadata":{"state":"installed","has_backdrop":false}"#);
    let no_logo = item("nologo", r#","metadata":{"state":"installed","has_backdrop":true}"#);
    let uninstalled = item("uninstalled", r#","logo_url":"/l.png","metadata":{"state":"not_installed","has_backdrop":true}"#);
    let good = item("good", GAME);
    assert_eq!(slides(&[row("games", &[cover_only, no_logo, uninstalled, good])]), ["good"]);
}

#[wasm_bindgen_test]
fn favorites_are_the_last_resort() {
    home_player_web::i18n::set_language("en");
    assert_eq!(slides(&[row("favorites", &[item("fav", "")])]), ["fav"]);
}

#[wasm_bindgen_test]
fn slides_go_round_at_both_ends() {
    home_player_web::i18n::set_language("en");
    assert_eq!(step_slide(2, 1, 3), 0);
    assert_eq!(step_slide(0, -1, 3), 2);
    assert_eq!(step_slide(0, 1, 0), 0);
}

#[wasm_bindgen_test]
fn a_pointer_turns_the_slide_only_at_the_sides_and_never_on_the_rail() {
    home_player_web::i18n::set_language("en");
    let (width, rail) = (1920.0, 238.0);
    assert_eq!(pointer_edge(100.0, width, rail), 0);
    assert_eq!(pointer_edge(250.0, width, rail), -1);
    assert_eq!(pointer_edge(1000.0, width, rail), 0);
    assert_eq!(pointer_edge(1900.0, width, rail), 1);
}

fn with_metadata(json: &str, progress: Option<f64>) -> Item {
    let progress = progress.map(|p| format!(r#","progress":{p}"#)).unwrap_or_default();
    serde_json::from_str(&format!(
        r#"{{"id":"x","title":"T","type":"movie","action":{{"type":"url","value":"u"}},"metadata":{json}{progress}}}"#
    ))
    .unwrap()
}

#[wasm_bindgen_test]
fn clock_reads_as_people_say_it() {
    home_player_web::i18n::set_language("en");
    assert_eq!(clock(45.0), "45 min");
    assert_eq!(clock(60.0), "1 h");
    assert_eq!(clock(72.0), "1 h 12 min");
    home_player_web::i18n::set_language("sv");
    assert_eq!(clock(80.0), "1 h 20 min");
    home_player_web::i18n::set_language("en");
}

#[wasm_bindgen_test]
fn ratings_show_out_of_ten_whatever_the_source() {
    home_player_web::i18n::set_language("en");
    assert_eq!(rating_label(84.0), "8.4");
    assert_eq!(rating_label(100.0), "10.0");
    home_player_web::i18n::set_language("sv");
    assert_eq!(rating_label(83.0), "8,3");
}

#[wasm_bindgen_test]
fn an_unstarted_title_says_what_it_is() {
    home_player_web::i18n::set_language("en");
    let facts = hero_facts(&with_metadata(
        r#"{"year":2024,"runtime_minutes":120,"certificate":"PG-13","rating":84,"genres":["Drama","War"]}"#,
        None,
    ));
    assert_eq!(
        facts,
        [
            Fact::Plain("2024".into()),
            Fact::Plain("2 h".into()),
            Fact::Certificate("PG-13".into()),
            Fact::Rating("8.4".into()),
            Fact::Plain("Drama".into()),
            Fact::Plain("War".into()),
        ]
    );
}

#[wasm_bindgen_test]
fn a_title_underway_says_what_is_left_instead() {
    home_player_web::i18n::set_language("en");
    let facts = hero_facts(&with_metadata(
        r#"{"year":2024,"runtime_minutes":120,"genres":["Drama"]}"#,
        Some(0.5),
    ));
    assert_eq!(facts, [Fact::Plain("1 h left".into()), Fact::Plain("2024".into())]);
}

#[wasm_bindgen_test]
fn a_game_names_its_store() {
    home_player_web::i18n::set_language("en");
    let facts = hero_facts(&with_metadata(r#"{"source":"steam"}"#, None));
    assert_eq!(facts, [Fact::Plain("Steam".into())]);
}

#[wasm_bindgen_test]
fn a_series_never_says_how_long_is_left() {
    home_player_web::i18n::set_language("en");
    let series: Item = serde_json::from_str(
        r#"{"id":"s","title":"S","type":"series","progress":0.29,"metadata":{"runtime_minutes":45,"year":2020},
            "action":{"type":"details","value":"s"}}"#,
    )
    .unwrap();
    assert_eq!(hero_facts(&series)[0], Fact::Plain("2020".into()));
}

/// Left alone, the carousel goes round a couple of times and then rests, so a TV
/// left on the home screen draws nothing.
#[wasm_bindgen_test]
fn an_untouched_carousel_settles_after_its_rounds() {
    home_player_web::i18n::set_language("en");
    assert!(!carousel_settled(0, 6));
    assert!(!carousel_settled(SETTLE_ROUNDS * 6 - 1, 6));
    assert!(carousel_settled(SETTLE_ROUNDS * 6, 6));
}

/// One slide has no timer to hold.
#[wasm_bindgen_test]
fn a_single_slide_never_counts_as_settled() {
    home_player_web::i18n::set_language("en");
    assert!(!carousel_settled(100, 1));
    assert!(!carousel_settled(100, 0));
}


// --- recent and new games ---------------------------------------------------

const NOW: f64 = 10_000_000.0;
const DAY: f64 = 86_400.0;

fn slides_at(rows: &[String]) -> Vec<String> {
    let parsed: Vec<Row> = serde_json::from_str(&format!("[{}]", rows.join(","))).unwrap();
    select_slides_at(&parsed, NOW).into_iter().map(|i| i.id).collect()
}

fn retro(id: &str, state: &str, key: &str, days_ago: f64) -> String {
    let t = NOW - days_ago * DAY;
    item(id, &format!(
        r#","type":"game","poster_url":"/p.jpg","metadata":{{"state":"{state}","{key}":{t}}}"#
    )).replace(r#""type":"movie","#, "")
}

#[wasm_bindgen_test]
fn a_retro_game_played_lately_is_a_slide_without_logo_or_backdrop() {
    home_player_web::i18n::set_language("en");
    assert_eq!(RECENT_DAYS, 30.0);
    let found = slides_at(&[row("games", &[retro("snes", "installed", "last_played", 2.0)])]);
    assert_eq!(found, ["snes"]);
}

#[wasm_bindgen_test]
fn a_game_added_lately_is_a_slide() {
    home_player_web::i18n::set_language("en");
    let found = slides_at(&[row("games", &[retro("new", "installed", "added_at", 3.0)])]);
    assert_eq!(found, ["new"]);
}

#[wasm_bindgen_test]
fn a_game_played_long_ago_is_not() {
    home_player_web::i18n::set_language("en");
    let found = slides_at(&[row("games", &[retro("old", "installed", "last_played", 60.0)])]);
    assert!(found.is_empty());
}

#[wasm_bindgen_test]
fn a_game_that_is_not_installed_is_not_recent() {
    home_player_web::i18n::set_language("en");
    let found = slides_at(&[row("games", &[retro("nope", "not_installed", "added_at", 1.0)])]);
    assert!(found.is_empty());
}

#[wasm_bindgen_test]
fn the_most_recent_game_comes_first() {
    home_player_web::i18n::set_language("en");
    let found = slides_at(&[row("games", &[
        retro("older", "installed", "last_played", 9.0),
        retro("newer", "installed", "added_at", 1.0),
    ])]);
    assert_eq!(found, ["newer", "older"]);
}

#[wasm_bindgen_test]
fn wall_art_is_none_for_box_art_only() {
    home_player_web::i18n::set_language("en");
    let parse = |extra: &str| -> Item {
        serde_json::from_str(&item("g", extra).replace(r#""type":"movie","#, "")).unwrap()
    };
    let boxart = parse(r#","type":"game","poster_url":"/p.jpg""#);
    assert_eq!(wall_art(&boxart, "http://b"), None);
    let backdrop = parse(r#","type":"game","poster_url":"/p.jpg","metadata":{"has_backdrop":true}"#);
    assert_eq!(wall_art(&backdrop, "http://b"), Some("http://b/art/g.jpg".to_string()));
}

#[wasm_bindgen_test]
fn hero_genres_are_said_in_the_current_language() {
    home_player_web::i18n::set_language("sv");
    let facts = hero_facts(&with_metadata(r#"{"genres":["Animation","Anime"]}"#, None));
    assert_eq!(facts, [Fact::Plain("Animerat".into()), Fact::Plain("Anime".into())]);
}
