use home_player_web::components::browse::{
    browse_nav, enters_rail, flat_index, focus_at, grid_for, load_target, rail_position,
    should_fetch_more, visible_range, COLUMNS, PAGE, SOURCES,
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
fn focus_at_is_the_inverse_of_flat_index() {
    let at = focus_at(COLUMNS * 3 + 2);
    assert_eq!((at.row, at.col, at.on_hero), (3, 2, false));
    assert_eq!(flat_index(at), COLUMNS * 3 + 2);
}

#[wasm_bindgen_test]
fn a_jump_loads_past_its_target_so_the_view_fills() {
    assert_eq!(load_target(100, 500), 100 + PAGE);
}

#[wasm_bindgen_test]
fn a_jump_never_asks_for_more_than_exists() {
    assert_eq!(load_target(490, 500), 500);
}

#[wasm_bindgen_test]
fn right_enters_the_rail_from_the_last_column() {
    assert!(enters_rail(focus(0, COLUMNS - 1), COLUMNS * 3));
    assert!(!enters_rail(focus(0, COLUMNS - 2), COLUMNS * 3));
}

#[wasm_bindgen_test]
fn right_enters_the_rail_from_the_end_of_a_short_final_row() {
    // The last row is often short, and there is nothing else for Right to do.
    assert!(enters_rail(focus(1, 1), COLUMNS + 2));
    assert!(!enters_rail(focus(1, 0), COLUMNS + 2));
}

#[wasm_bindgen_test]
fn the_focused_card_decides_the_letter_while_it_is_in_view() {
    assert_eq!(rail_position(50, Some((48, 71))), 50);
}

#[wasm_bindgen_test]
fn scrolling_the_focused_card_away_hands_the_letter_to_what_is_on_screen() {
    assert_eq!(rail_position(5, Some((120, 143))), 120);
    assert_eq!(rail_position(300, Some((120, 143))), 120);
}

#[wasm_bindgen_test]
fn without_a_scroll_to_go_on_the_focused_card_decides() {
    assert_eq!(rail_position(50, None), 50);
}

#[wasm_bindgen_test]
fn visible_range_counts_rows_mostly_on_screen() {
    // Rows 300px apart starting at 24px, 900px of view.
    assert_eq!(visible_range(0.0, 900.0, 24.0, 300.0, 300), Some((0, COLUMNS * 3 - 1)));
    // Row 0's middle (174) has gone by 200, and row 3's (1074) has arrived by 1100.
    assert_eq!(visible_range(200.0, 900.0, 24.0, 300.0, 300), Some((COLUMNS, COLUMNS * 4 - 1)));
}

#[wasm_bindgen_test]
fn visible_range_stops_at_what_is_loaded() {
    assert_eq!(visible_range(0.0, 900.0, 24.0, 300.0, 8), Some((0, 7)));
}

#[wasm_bindgen_test]
fn visible_range_of_nothing_is_nothing() {
    assert_eq!(visible_range(0.0, 900.0, 24.0, 300.0, 0), None);
    assert_eq!(visible_range(0.0, 900.0, 24.0, 0.0, 8), None);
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

#[wasm_bindgen_test]
fn source_chips_cover_the_games_with_no_store() {
    let values: Vec<&str> = SOURCES.iter().map(|(v, _)| *v).collect();
    assert!(values.contains(&"local"));
    assert!(values.contains(&"retro"));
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
    assert!(focused_item(&rows, last, None).unwrap().is_browse_entry());
}

#[wasm_bindgen_test]
fn arrowing_right_off_the_last_game_reaches_the_entry() {
    let rows = with_browse_entry(vec![row("games", 2)]);
    let grid = focus_grid(&rows);
    let at_last_game = Focus { row: 0, col: 1, on_hero: false };
    let next = move_focus(&grid, at_last_game, Direction::Right);
    assert!(focused_item(&rows, next, None).unwrap().is_browse_entry());
}

#[wasm_bindgen_test]
fn an_empty_games_row_is_just_the_entry() {
    let rows = with_browse_entry(vec![row("games", 0)]);
    assert_eq!(focus_grid(&rows).rows(), vec![1]);
    let only = Focus { row: 0, col: 0, on_hero: false };
    assert!(focused_item(&rows, only, None).unwrap().is_browse_entry());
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
    assert!(focused_item(&rows, last, None).unwrap().is_requests_overflow());
}

#[wasm_bindgen_test]
fn requests_url_carries_media_and_paging() {
    let url = home_player_web::api::requests_url("http://x:9600/", "series", 20, 40);
    assert!(url.starts_with("http://x:9600/requests?"));
    assert!(url.contains("media=series"));
    assert!(url.contains("limit=20"));
    assert!(url.contains("offset=40"));
}

#[wasm_bindgen_test]
fn scrollers_of_glowing_controls_leave_room_for_the_glow() {
    const SCSS: &str = include_str!("../styles/app.scss");
    assert!(SCSS.contains("@mixin glow-room"));
    for selector in [".browse-chips {", ".series-seasons {", ".subtitle-options, .audio-options {"] {
        let rule = SCSS.split(selector).nth(1).expect(selector).split('}').next().unwrap();
        assert!(rule.contains("@include glow-room"), "{selector}");
    }
}

#[wasm_bindgen_test]
fn glow_room_survives_the_box_sizing_and_panel_clip() {
    const SCSS: &str = include_str!("../styles/app.scss");
    let rule = |sel: &str| SCSS.split(sel).nth(1).expect(sel).split('}').next().unwrap().to_string();
    // border-box: the 14rem of padding must not eat the 50vh cap.
    assert!(rule(".subtitle-options, .audio-options {").contains("calc(50vh + 14rem)"));
    // chips and episodes get inline room too.
    assert!(rule(".browse-chips {").contains("glow-room(true)"));
    assert!(rule(".series-episodes {").contains("padding: 4rem 5rem 8rem 4rem"));
    // inside the 5rem-padded panel the glow is tightened to fit.
    assert!(SCSS.contains(".overlay-panel .hero-btn.focused"));
}
