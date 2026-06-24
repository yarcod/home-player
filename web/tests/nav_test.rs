use home_player_web::nav::{move_focus, Direction, Focus, Grid};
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
    let f = Focus { row: 0, col: 2, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Up);
    assert_eq!((n.on_hero, n.row, n.col), (true, 0, 2));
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
