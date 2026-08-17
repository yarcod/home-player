use home_player_web::components::browse::{
    available_letters, browse_nav, first_index_for_letter, flat_index, grid_for,
    should_fetch_more, COLUMNS, PAGE, SOURCES,
};
use home_player_web::model::{Action, ActionType, Item, ItemType};
use home_player_web::nav::{Direction, Focus};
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
