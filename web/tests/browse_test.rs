use home_player_web::components::browse::{
    available_letters, browse_nav, first_index_for_letter, flat_index, grid_for,
    should_fetch_more, COLUMNS, PAGE, SOURCES,
};
use home_player_web::model::{Action, ActionType, CardStyle, Item, ItemType, Row};
use home_player_web::nav::{move_focus, Direction, Focus};
use home_player_web::{focus_grid, focused_item, with_browse_entry};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn game(title: &str) -> Item {
    Item {
        id: format!("gamesync:steam-{title}"),
        title: title.into(),
        subtitle: None,
        item_type: ItemType::Game,
        image_url: None,
        poster_url: None,
        logo_url: None,
        progress: None,
        metadata: serde_json::json!({"state": "not_installed", "source": "steam"}),
        action: Action { action_type: ActionType::Details, value: "x".into() },
    }
}

fn games(titles: &[&str]) -> Vec<Item> {
    titles.iter().map(|t| game(t)).collect()
}

fn row(id: &str, n: usize) -> Row {
    Row {
        id: id.into(),
        title: id.into(),
        card_style: CardStyle::LandscapeInset,
        priority: 1,
        items: (0..n).map(|i| game(&format!("g{i}"))).collect(),
    }
}

fn focus(row: usize, col: usize) -> Focus {
    Focus { row, col, on_hero: false }
}

// --- grid shape -------------------------------------------------------------

#[wasm_bindgen_test]
fn empty_catalogue_has_an_empty_grid() {
    assert_eq!(grid_for(0).rows(), Vec::<usize>::new());
}

#[wasm_bindgen_test]
fn exact_multiple_fills_whole_rows() {
    assert_eq!(grid_for(COLUMNS * 2).rows(), vec![COLUMNS, COLUMNS]);
}

#[wasm_bindgen_test]
fn remainder_becomes_a_short_final_row() {
    assert_eq!(grid_for(COLUMNS + 2).rows(), vec![COLUMNS, 2]);
}

#[wasm_bindgen_test]
fn fewer_items_than_one_row() {
    assert_eq!(grid_for(3).rows(), vec![3]);
}

#[wasm_bindgen_test]
fn flat_index_maps_row_and_column() {
    assert_eq!(flat_index(focus(0, 0)), 0);
    assert_eq!(flat_index(focus(1, 0)), COLUMNS);
    assert_eq!(flat_index(focus(2, 3)), COLUMNS * 2 + 3);
}

// --- paging -----------------------------------------------------------------

#[wasm_bindgen_test]
fn does_not_fetch_when_everything_is_loaded() {
    assert!(!should_fetch_more(focus(0, 0), 10, 10));
}

#[wasm_bindgen_test]
fn fetches_when_focus_nears_the_last_loaded_row() {
    // 3 rows loaded, more to come: arriving at row 1 is within two rows.
    assert!(should_fetch_more(focus(1, 0), COLUMNS * 3, 500));
}

#[wasm_bindgen_test]
fn does_not_fetch_while_focus_is_far_from_the_end() {
    assert!(!should_fetch_more(focus(0, 0), COLUMNS * 10, 500));
}

#[wasm_bindgen_test]
fn a_partial_final_row_still_counts_as_a_row() {
    // 13 items with COLUMNS=6 is three rows, the last one short.
    assert!(should_fetch_more(focus(1, 0), 13, 500));
}

#[wasm_bindgen_test]
fn page_size_is_sane() {
    assert!(PAGE >= COLUMNS * 2, "a page should cover several grid rows");
    assert!(PAGE <= 200, "backend rejects limits above 200");
}

// --- navigation -------------------------------------------------------------

#[wasm_bindgen_test]
fn navigation_moves_within_the_grid() {
    let (next, _) = browse_nav(focus(0, 0), Direction::Right, COLUMNS * 3, 500);
    assert_eq!(next.col, 1);
    assert_eq!(next.row, 0);
}

#[wasm_bindgen_test]
fn navigating_down_requests_the_next_page_near_the_end() {
    let (_, fetch) = browse_nav(focus(0, 0), Direction::Down, COLUMNS * 2, 500);
    assert!(fetch);
}

#[wasm_bindgen_test]
fn navigating_in_a_fully_loaded_catalogue_never_fetches() {
    let (_, fetch) = browse_nav(focus(0, 0), Direction::Down, 12, 12);
    assert!(!fetch);
}

// --- the A to Z rail --------------------------------------------------------

#[wasm_bindgen_test]
fn rail_finds_the_first_title_for_a_letter() {
    let items = games(&["Alan Wake", "Doom", "Dishonored", "Portal"]);
    assert_eq!(first_index_for_letter(&items, 'D'), Some(1));
    assert_eq!(first_index_for_letter(&items, 'P'), Some(3));
}

#[wasm_bindgen_test]
fn rail_is_case_insensitive() {
    let items = games(&["doom eternal"]);
    assert_eq!(first_index_for_letter(&items, 'D'), Some(0));
}

#[wasm_bindgen_test]
fn rail_returns_none_for_a_letter_with_no_titles() {
    assert_eq!(first_index_for_letter(&games(&["Portal"]), 'Z'), None);
}

#[wasm_bindgen_test]
fn rail_handles_titles_starting_with_a_digit() {
    // "7 Days to Die" must not match any letter, and must not panic.
    let items = games(&["7 Days to Die", "Portal"]);
    assert_eq!(first_index_for_letter(&items, 'P'), Some(1));
}

#[wasm_bindgen_test]
fn available_letters_reflects_the_loaded_titles() {
    let items = games(&["Alan Wake", "Portal", "Portal 2"]);
    assert_eq!(available_letters(&items), vec!['A', 'P']);
}

#[wasm_bindgen_test]
fn available_letters_is_empty_for_an_empty_catalogue() {
    assert!(available_letters(&[]).is_empty());
}

// --- filters ----------------------------------------------------------------

#[wasm_bindgen_test]
fn source_chips_lead_with_all() {
    assert_eq!(SOURCES[0].0, "", "the first chip must be the unfiltered one");
    assert_eq!(SOURCES[0].1, "All");
}

#[wasm_bindgen_test]
fn source_chips_cover_the_installable_stores() {
    let values: Vec<&str> = SOURCES.iter().map(|(v, _)| *v).collect();
    assert!(values.contains(&"steam"));
    assert!(values.contains(&"epic"));
}

// --- the catalogue entry is a real, navigable item --------------------------

#[wasm_bindgen_test]
fn browse_entry_is_appended_to_the_games_row() {
    let rows = vec![row("games", 2), row("continue-watching", 3)];
    let out = with_browse_entry(rows);
    let games = out.iter().find(|r| r.id == "games").unwrap();
    assert_eq!(games.items.len(), 3, "entry appended");
    assert!(games.items.last().unwrap().is_browse_entry());
    // Other rows are untouched.
    assert_eq!(out.iter().find(|r| r.id == "continue-watching").unwrap().items.len(), 3);
}

#[wasm_bindgen_test]
fn browse_entry_is_last_so_it_sits_after_your_games() {
    let out = with_browse_entry(vec![row("games", 3)]);
    let items = &out[0].items;
    assert!(items.last().unwrap().is_browse_entry());
    assert!(!items[0].is_browse_entry());
}

#[wasm_bindgen_test]
fn no_games_row_means_no_entry() {
    let out = with_browse_entry(vec![row("continue-watching", 2)]);
    assert!(out.iter().all(|r| r.items.iter().all(|i| !i.is_browse_entry())));
}

#[wasm_bindgen_test]
fn the_entry_is_reachable_by_the_focus_grid() {
    // The bug this guards: the grid is built from row.items, so an entry
    // rendered outside that list has no coordinate and arrows can never
    // land on it.
    let rows = with_browse_entry(vec![row("games", 2)]);
    let grid = focus_grid(&rows);
    assert_eq!(grid.rows(), vec![3]);

    let last = Focus { row: 0, col: 2, on_hero: false };
    assert!(focused_item(&rows, last).unwrap().is_browse_entry());
}

#[wasm_bindgen_test]
fn arrowing_right_off_the_last_game_reaches_the_entry() {
    let rows = with_browse_entry(vec![row("games", 2)]);
    let grid = focus_grid(&rows);
    let at_last_game = Focus { row: 0, col: 1, on_hero: false };
    let next = move_focus(&grid, at_last_game, Direction::Right);
    assert!(focused_item(&rows, next).unwrap().is_browse_entry());
}

#[wasm_bindgen_test]
fn an_empty_games_row_is_just_the_entry() {
    let rows = with_browse_entry(vec![row("games", 0)]);
    assert_eq!(focus_grid(&rows).rows(), vec![1]);
    let only = Focus { row: 0, col: 0, on_hero: false };
    assert!(focused_item(&rows, only).unwrap().is_browse_entry());
}

// --- the requests overflow sentinel -----------------------------------------

fn overflow_item(row_id: &str) -> Item {
    let raw = format!(
        r#"{{"id":"requests:overflow:{row_id}","title":"Requests","type":"upcoming",
            "metadata":{{"count":3,"row_id":"{row_id}"}},
            "action":{{"type":"details","value":"x"}}}}"#
    );
    serde_json::from_str(&raw).expect("item parses")
}

#[wasm_bindgen_test]
fn the_overflow_sentinel_is_recognised() {
    assert!(overflow_item("upcoming-movies").is_requests_overflow());
    assert!(!game("Portal").is_requests_overflow());
}

#[wasm_bindgen_test]
fn the_browse_entry_is_not_the_requests_overflow() {
    // Two sentinels, two destinations; confusing them would open the wrong one.
    assert!(!Item::browse_entry().is_requests_overflow());
    assert!(!overflow_item("upcoming-movies").is_browse_entry());
}

#[wasm_bindgen_test]
fn the_sentinel_knows_which_media_it_covers() {
    assert_eq!(overflow_item("upcoming-movies").overflow_media(), "movie");
    assert_eq!(overflow_item("upcoming-episodes").overflow_media(), "series");
}

#[wasm_bindgen_test]
fn an_overflow_without_a_row_id_defaults_to_movies() {
    let raw = r#"{"id":"requests:overflow","title":"Requests","type":"upcoming",
                  "metadata":{},"action":{"type":"details","value":"x"}}"#;
    let item: Item = serde_json::from_str(raw).unwrap();
    assert_eq!(item.overflow_media(), "movie");
}

#[wasm_bindgen_test]
fn the_sentinel_is_navigable_like_any_other_card() {
    // The bug that made "Browse library" unreachable: a sentinel rendered as
    // decoration has no grid coordinate to land on.
    let mut rows = vec![row("upcoming-movies", 2)];
    rows[0].items.push(overflow_item("upcoming-movies"));
    let grid = focus_grid(&rows);
    assert_eq!(grid.rows(), vec![3]);

    let last = Focus { row: 0, col: 2, on_hero: false };
    assert!(focused_item(&rows, last).unwrap().is_requests_overflow());
}

#[wasm_bindgen_test]
fn requests_url_carries_media_and_paging() {
    let url = home_player_web::api::requests_url("http://x:9600/", "series", 20, 40);
    assert!(url.starts_with("http://x:9600/requests?"));
    assert!(url.contains("media=series"));
    assert!(url.contains("limit=20"));
    assert!(url.contains("offset=40"));
}
