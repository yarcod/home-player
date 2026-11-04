use home_player_web::nav::{move_focus, Direction, Focus, Grid};
use home_player_web::scroll::{
    edge_scroll_speed, note_key_focus, note_pointer_focus, should_scroll_for_focus,
    EDGE_INNER, EDGE_OUTER, MAX_EDGE_SPEED_PX,
};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn grid() -> Grid {
    Grid::new(vec![3, 5, 2]) // three rows
}

#[wasm_bindgen_test]
fn down_from_hero_enters_first_row() {
    let f = Focus { row: 0, col: 0, on_hero: true };
    let n = move_focus(&grid(), f, Direction::Down);
    assert_eq!((n.on_hero, n.row, n.col), (false, 0, 0));
}

#[wasm_bindgen_test]
fn up_from_first_row_returns_to_hero() {
    // The column resets on the way in. It used to carry over, which was
    // harmless while the hero ignored it — but col now indexes the hero's own
    // buttons, and column 2 of a row is not a third hero button.
    let f = Focus { row: 0, col: 2, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Up);
    assert_eq!((n.on_hero, n.row, n.col), (true, 0, 0));
}

#[wasm_bindgen_test]
fn right_clamps_at_row_end() {
    let f = Focus { row: 0, col: 2, on_hero: false }; // row 0 len 3 -> max col 2
    let n = move_focus(&grid(), f, Direction::Right);
    assert_eq!(n.col, 2);
}

#[wasm_bindgen_test]
fn left_clamps_at_zero() {
    let f = Focus { row: 1, col: 0, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Left);
    assert_eq!(n.col, 0);
}

#[wasm_bindgen_test]
fn changing_rows_clamps_col_to_new_row_length() {
    // from row 1 (len 5) col 4 down to row 2 (len 2) -> col clamps to 1
    let f = Focus { row: 1, col: 4, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Down);
    assert_eq!((n.row, n.col), (2, 1));
}

#[wasm_bindgen_test]
fn down_clamps_at_last_row() {
    let f = Focus { row: 2, col: 0, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Down);
    assert_eq!((n.row, n.col), (2, 0));
}

#[wasm_bindgen_test]
fn parses_directions() {
    assert_eq!(Direction::from_str("up"), Some(Direction::Up));
    assert_eq!(Direction::from_str("down"), Some(Direction::Down));
    assert_eq!(Direction::from_str("left"), Some(Direction::Left));
    assert_eq!(Direction::from_str("right"), Some(Direction::Right));
    assert_eq!(Direction::from_str("select"), Some(Direction::Select));
    assert_eq!(Direction::from_str("back"), Some(Direction::Back));
    assert_eq!(Direction::from_str("info"), Some(Direction::Info));
    assert_eq!(Direction::from_str("bogus"), None);
}

#[wasm_bindgen_test]
fn info_does_not_move_focus() {
    let f = Focus { row: 1, col: 2, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Info);
    assert_eq!((n.row, n.col, n.on_hero), (1, 2, false));
}

#[wasm_bindgen_test]
fn zero_length_row_navigation_does_not_panic() {
    let grid_with_empty = Grid::new(vec![3, 0, 2]); // row 1 is empty

    // Focus on the zero-length row
    let f = Focus { row: 1, col: 0, on_hero: false };

    // Test Right on zero-length row: col should clamp to 0 (last_col for empty row)
    let n = move_focus(&grid_with_empty, f, Direction::Right);
    assert_eq!((n.row, n.col), (1, 0));

    // Test Left on zero-length row: col should remain 0
    let n = move_focus(&grid_with_empty, f, Direction::Left);
    assert_eq!((n.row, n.col), (1, 0));

    // Test Down from zero-length row to next row: col should clamp to max of row 2 (len 2 -> max 1)
    let n = move_focus(&grid_with_empty, f, Direction::Down);
    assert_eq!((n.row, n.col), (2, 0));

    // Test Up from zero-length row to previous row: col should clamp to max of row 0 (len 3 -> max 2)
    let n = move_focus(&grid_with_empty, f, Direction::Up);
    assert_eq!((n.row, n.col), (0, 0));
}

// --- the hero's own action row ----------------------------------------------

#[wasm_bindgen_test]
fn left_and_right_on_the_hero_leave_focus_to_the_carousel() {
    // They turn the slide, which the app does; focus itself stays put.
    let grid = Grid::new(vec![3]);
    let hero = Focus { row: 0, col: 0, on_hero: true };
    assert_eq!(move_focus(&grid, hero, Direction::Right), hero);
    assert_eq!(move_focus(&grid, hero, Direction::Left), hero);
}

#[wasm_bindgen_test]
fn up_from_play_reaches_more_info_and_down_comes_back() {
    let grid = Grid::new(vec![3]);
    let play = Focus { row: 0, col: 0, on_hero: true };
    let info = move_focus(&grid, play, Direction::Up);
    assert_eq!((info.on_hero, info.col), (true, 1));
    assert_eq!(move_focus(&grid, info, Direction::Up), info);
    assert_eq!(move_focus(&grid, info, Direction::Down), play);
}

#[wasm_bindgen_test]
fn more_info_comes_back_to_play_even_with_no_rows_below() {
    let info = Focus { row: 0, col: 1, on_hero: true };
    assert_eq!(move_focus(&Grid::new(vec![]), info, Direction::Down).col, 0);
}

#[wasm_bindgen_test]
fn entering_the_hero_resets_the_column() {
    // A column index from a long row is not a hero button; carrying it over
    // would focus a button that does not exist.
    let grid = Grid::new(vec![8]);
    let deep_in_row = Focus { row: 0, col: 7, on_hero: false };
    let hero = move_focus(&grid, deep_in_row, Direction::Up);
    assert!(hero.on_hero);
    assert_eq!(hero.col, 0);
}

#[wasm_bindgen_test]
fn down_from_play_enters_the_rows_at_their_start() {
    let grid = Grid::new(vec![8]);
    let play = Focus { row: 0, col: 0, on_hero: true };
    let row = move_focus(&grid, play, Direction::Down);
    assert!(!row.on_hero);
    assert_eq!(row.col, 0);
}

// --- pointer-driven scrolling ------------------------------------------------

const W: f64 = 1000.0;

#[wasm_bindgen_test]
fn the_middle_of_the_screen_never_scrolls() {
    // The bug this guards: hovering any off-centre card centred it, which
    // slid it out from under the cursor and made cards hard to click.
    for x in [250.0, 400.0, 500.0, 600.0, 750.0] {
        assert_eq!(edge_scroll_speed(x, W), 0.0, "x={x} must not scroll");
    }
}

#[wasm_bindgen_test]
fn the_left_edge_scrolls_left_and_the_right_edge_right() {
    assert!(edge_scroll_speed(10.0, W) < 0.0);
    assert!(edge_scroll_speed(990.0, W) > 0.0);
}

#[wasm_bindgen_test]
fn both_edges_behave_symmetrically() {
    // The old behaviour scrolled right freely but needed the pointer to leave
    // and re-enter the window before it would go left.
    assert_eq!(edge_scroll_speed(10.0, W).abs(), edge_scroll_speed(990.0, W).abs());
    assert_eq!(edge_scroll_speed(150.0, W).abs(), edge_scroll_speed(850.0, W).abs());
}

#[wasm_bindgen_test]
fn speed_ramps_with_depth_into_the_zone() {
    // Dwelling just inside nudges; pushing to the rim moves fast. A single
    // threshold gives one speed and no control.
    let just_inside = edge_scroll_speed(190.0, W).abs();
    let halfway = edge_scroll_speed(140.0, W).abs();
    let at_the_rim = edge_scroll_speed(20.0, W).abs();
    assert!(just_inside < halfway, "{just_inside} < {halfway}");
    assert!(halfway < at_the_rim, "{halfway} < {at_the_rim}");
}

#[wasm_bindgen_test]
fn the_ramp_is_gentle_early_and_steep_late() {
    // Squared, so a high top speed does not make the whole zone twitchy.
    // Halfway through the ramp should be well under half speed.
    let midpoint = edge_scroll_speed(140.0, W).abs();
    assert!(midpoint < MAX_EDGE_SPEED_PX * 0.35, "midpoint was {midpoint}");
}

#[wasm_bindgen_test]
fn the_top_speed_actually_traverses_a_row() {
    // ~15 cards a second at 60fps. Two earlier attempts were too slow to
    // browse with, so this floor is deliberately generous.
    assert!(MAX_EDGE_SPEED_PX >= 70.0, "top speed {MAX_EDGE_SPEED_PX} is too slow");
}

#[wasm_bindgen_test]
fn rows_must_not_use_css_smooth_scrolling() {
    // The reason two speed increases did nothing: edge scrolling assigns
    // scrollLeft every frame, and `scroll-behavior: smooth` turns each
    // assignment into an eased animation the next frame immediately
    // retargets, so effective speed collapses regardless of the constant.
    //
    // Asserted against the stylesheet source, not computed style: the test
    // page never loads app.scss, so getComputedStyle would return the default
    // and the check could never fail.
    const SCSS: &str = include_str!("../styles/app.scss");

    let rule = SCSS
        .split(".row-track {")
        .nth(1)
        .expect("a .row-track rule must exist");
    let body = rule.split('}').next().unwrap();
    assert!(
        !body.contains("scroll-behavior"),
        ".row-track must not set scroll-behavior; got: {body}"
    );
}

#[wasm_bindgen_test]
fn speed_is_capped_inside_the_inner_band() {
    // Below the inner boundary it is already full speed; going further must
    // not accelerate — and, crucially, must not stop either.
    assert_eq!(edge_scroll_speed(70.0, W).abs(), MAX_EDGE_SPEED_PX);
    assert_eq!(edge_scroll_speed(1.0, W).abs(), MAX_EDGE_SPEED_PX);
    assert_eq!(edge_scroll_speed(0.0, W).abs(), MAX_EDGE_SPEED_PX);
    assert_eq!(edge_scroll_speed(W, W).abs(), MAX_EDGE_SPEED_PX);
}

#[wasm_bindgen_test]
fn the_zone_boundaries_are_where_they_claim() {
    assert_eq!(EDGE_OUTER, 0.20);
    assert_eq!(EDGE_INNER, 0.08);
    // Exactly at the outer boundary: not yet scrolling.
    assert_eq!(edge_scroll_speed(200.0, W), 0.0);
    assert!(edge_scroll_speed(199.0, W) < 0.0);
}

#[wasm_bindgen_test]
fn the_zone_scales_with_viewport_width() {
    // 200px is the middle of a laptop window and the edge of a TV.
    assert_eq!(edge_scroll_speed(200.0, 1000.0), 0.0);
    assert!(edge_scroll_speed(200.0, 4000.0) < 0.0);
}

#[wasm_bindgen_test]
fn a_zero_width_viewport_never_scrolls() {
    assert_eq!(edge_scroll_speed(0.0, 0.0), 0.0);
}

#[wasm_bindgen_test]
fn key_focus_always_scrolls_and_hover_never_does() {
    // Keys must bring the card to you; the pointer is already looking at it,
    // and its scrolling is handled continuously instead.
    note_key_focus();
    assert!(should_scroll_for_focus());
    note_pointer_focus(500);
    assert!(!should_scroll_for_focus());
}

// --- finding what to scroll, with a library open over the homescreen ---------

fn add_to_body(html: &str) -> web_sys::Element {
    let doc = web_sys::window().unwrap().document().unwrap();
    let host = doc.create_element("div").unwrap();
    host.set_inner_html(html);
    doc.body().unwrap().append_child(&host).unwrap();
    host
}

#[wasm_bindgen_test]
fn an_open_library_owns_the_focused_card() {
    // The homescreen keeps its own focused card underneath the library, and it
    // comes first in the page: scrolling "the focused card" moved that one.
    let host = add_to_body(
        r#"<div class="card focused" id="home-card"></div>
           <div class="browse-grid"><div class="card focused" id="library-card"></div></div>"#,
    );
    assert_eq!(home_player_web::scroll::focused_card().unwrap().id(), "library-card");
    host.remove();
}

#[wasm_bindgen_test]
fn without_a_library_the_homescreen_card_is_the_focused_one() {
    let host = add_to_body(r#"<div class="card focused" id="home-card"></div>"#);
    assert_eq!(home_player_web::scroll::focused_card().unwrap().id(), "home-card");
    host.remove();
}

#[wasm_bindgen_test]
fn a_jump_scrolls_even_after_the_pointer_last_moved_focus() {
    use home_player_web::scroll::note_jump_focus;
    note_pointer_focus(500);
    note_jump_focus();
    assert!(should_scroll_for_focus());
    note_key_focus();
}

#[wasm_bindgen_test]
fn a_hover_right_after_a_jump_does_not_count() {
    // The list moving under a parked pointer fires a hover nobody made.
    use home_player_web::scroll::{hover_is_genuine, note_jump_focus};
    note_jump_focus();
    assert!(!hover_is_genuine());
}

#[wasm_bindgen_test]
fn edge_scrolling_leaves_a_pointer_on_an_opted_out_control_alone() {
    use home_player_web::scroll::track_at;
    let host = add_to_body(
        r#"<div class="row-track" style="position:fixed;inset:0;z-index:100"></div>
           <div data-no-edge-scroll style="position:fixed;top:0;right:0;width:100px;height:100%;z-index:101"></div>"#,
    );
    let win = web_sys::window().unwrap();
    let width = win.inner_width().unwrap().as_f64().unwrap();
    assert!(track_at(width - 10.0, 50.0).is_none(), "pointer is on the rail");
    assert!(track_at(10.0, 50.0).is_some(), "pointer is elsewhere at an edge");
    host.remove();
}

// --- pointer zones beside the rail --------------------------------------------

#[wasm_bindgen_test]
fn nothing_scrolls_while_pointing_at_the_rail() {
    use home_player_web::scroll::edge_scroll_speed_beside;
    assert_eq!(edge_scroll_speed_beside(100.0, 1920.0, 238.0), 0.0);
}

#[wasm_bindgen_test]
fn the_left_zone_starts_at_the_rail_and_the_right_zone_is_unchanged() {
    use home_player_web::scroll::{edge_scroll_speed, edge_scroll_speed_beside, MAX_EDGE_SPEED_PX};
    assert_eq!(edge_scroll_speed_beside(240.0, 1920.0, 238.0), -MAX_EDGE_SPEED_PX);
    assert_eq!(edge_scroll_speed_beside(1919.0, 1920.0, 238.0), edge_scroll_speed(1919.0, 1920.0));
}

#[wasm_bindgen_test]
fn the_page_scrolls_only_near_the_top_and_bottom() {
    use home_player_web::scroll::{vertical_scroll_speed, MAX_VERTICAL_SPEED_PX};
    // 9rem is 90px on a 1920-wide screen.
    assert_eq!(vertical_scroll_speed(500.0, 1080.0, 1920.0), 0.0);
    assert_eq!(vertical_scroll_speed(0.0, 1080.0, 1920.0), -MAX_VERTICAL_SPEED_PX);
    assert_eq!(vertical_scroll_speed(1080.0, 1080.0, 1920.0), MAX_VERTICAL_SPEED_PX);
    let shallow = vertical_scroll_speed(1000.0, 1080.0, 1920.0);
    assert!(shallow > 0.0 && shallow < MAX_VERTICAL_SPEED_PX / 2.0);
}
