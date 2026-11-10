use home_player_web::model::{ActionType, Row};
use home_player_web::nav::Focus;
use home_player_web::{focus_grid, focused_item, selected_action};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn rows() -> Vec<Row> {
    serde_json::from_str(r#"[
      {"id":"continue-watching","title":"C","card_style":"landscape-inset","priority":10,
       "items":[
         {"id":"a","title":"A","type":"movie","progress":0.3,"action":{"type":"url","value":"u1"}},
         {"id":"b","title":"B","type":"movie","action":{"type":"exec","value":"firefox"}}
       ]},
      {"id":"apps","title":"Apps","card_style":"poster","priority":80,
       "items":[{"id":"c","title":"C","type":"app","action":{"type":"exec","value":"kate"}}]}
    ]"#).unwrap()
}

#[wasm_bindgen_test]
fn grid_reflects_row_lengths() {
    let g = focus_grid(&rows());
    // row 0 has 2 items, row 1 has 1 item
    let f = Focus { row: 0, col: 1, on_hero: false };
    // moving right clamps at col 1 (len 2 -> max 1)
    assert_eq!(home_player_web::nav::move_focus(&g, f, home_player_web::nav::Direction::Right).col, 1);
}

#[wasm_bindgen_test]
fn selected_action_for_focused_card() {
    let f = Focus { row: 0, col: 1, on_hero: false };
    let a = selected_action(&rows(), f, None).unwrap();
    assert_eq!(a.action_type, ActionType::Exec);
    assert_eq!(a.value, "firefox");
}

#[wasm_bindgen_test]
fn selected_action_on_hero_uses_hero_item() {
    let f = Focus { row: 0, col: 0, on_hero: true };
    // On the hero, what's selected is the slide on screen.
    let slide = rows()[0].items[0].clone();
    let a = selected_action(&rows(), f, Some(&slide)).unwrap();
    assert_eq!(a.value, "u1");
}

#[wasm_bindgen_test]
fn focused_item_returns_card_under_focus() {
    // Used by Info (spec R7) to know which item's overlay to open.
    let f = Focus { row: 0, col: 1, on_hero: false };
    assert_eq!(focused_item(&rows(), f, None).unwrap().id, "b");
}

#[wasm_bindgen_test]
fn focused_item_on_hero_returns_hero_item() {
    let f = Focus { row: 0, col: 0, on_hero: true };
    let slide = rows()[0].items[0].clone();
    assert_eq!(focused_item(&rows(), f, Some(&slide)).unwrap().id, "a");
}

#[wasm_bindgen_test]
fn focus_starts_on_the_hero_only_if_there_is_one() {
    assert!(home_player_web::section_start(true).on_hero);
    assert!(!home_player_web::section_start(false).on_hero);
}

fn item(kind: &str, action: &str) -> home_player_web::model::Item {
    serde_json::from_str(&format!(
        r#"{{"id":"x","title":"X","type":"{kind}","action":{{"type":"{action}","value":"v"}}}}"#
    ))
    .unwrap()
}

#[wasm_bindgen_test]
fn select_on_film_opens_details_not_player() {
    use home_player_web::{select_route, SelectRoute};
    // Films and episodes go through their page; Play there starts them.
    assert_eq!(select_route(&item("movie", "url")), SelectRoute::DetailsPage);
    assert_eq!(select_route(&item("episode", "url")), SelectRoute::DetailsPage);
    // Games have the same page, which starts getting the gaming PC ready, installed
    // or not (a game not installed offers Install there).
    assert_eq!(select_route(&item("game", "moonlight")), SelectRoute::DetailsPage);
    assert_eq!(select_route(&item("game", "details")), SelectRoute::DetailsPage);
    // Everything else keeps its own way in.
    assert_eq!(select_route(&item("series", "details")), SelectRoute::Series);
    assert_eq!(select_route(&item("upcoming", "details")), SelectRoute::Dispatch);
    assert_eq!(select_route(&item("app", "exec")), SelectRoute::Dispatch);
}

#[wasm_bindgen_test]
fn rows_deferred_while_transition_active() {
    use home_player_web::transition::Phase;
    use home_player_web::{offer_rows, release_rows, rows_held};
    let mut pending = None;
    let older = rows();
    let mut newer = rows();
    newer.pop();
    let held = |phase: &Phase| rows_held(phase, false);

    // Mid-launch nothing is rebuilt; only the newest rows are kept.
    assert_eq!(offer_rows(&mut pending, held(&Phase::Holding), older), None);
    assert_eq!(offer_rows(&mut pending, held(&Phase::Holding), newer.clone()), None);
    assert_eq!(release_rows(&mut pending, held(&Phase::Committing)), None);

    // Back at rest they apply, once.
    assert_eq!(release_rows(&mut pending, held(&Phase::Idle)), Some(newer.clone()));
    assert_eq!(release_rows(&mut pending, held(&Phase::Idle)), None);

    // At rest, rows go straight through.
    assert_eq!(offer_rows(&mut pending, held(&Phase::Idle), newer.clone()), Some(newer));
}

/// A film playing reports its progress, which changes the rows every poll. Nothing
/// is rebuilt under the picture: the rows wait for the way back.
#[wasm_bindgen_test]
fn rows_deferred_while_a_film_or_app_is_up() {
    use home_player_web::transition::Phase;
    use home_player_web::{offer_rows, release_rows, rows_held};
    assert!(rows_held(&Phase::Content, false));
    let mut pending = None;
    assert_eq!(offer_rows(&mut pending, rows_held(&Phase::Content, false), rows()), None);
    assert_eq!(release_rows(&mut pending, rows_held(&Phase::Idle, false)), Some(rows()));
}

/// A row keeps its key, and so its cards and pictures, for as long as it is unchanged.
#[wasm_bindgen_test]
fn unchanged_rows_keep_their_keys() {
    use home_player_web::keyed_rows;
    let first = keyed_rows(&[], rows());
    let again = keyed_rows(&first, rows());
    assert_eq!(first, again, "the same rows again must keep every key");
}

/// Only the row that changed gets a new key; the rest keep theirs.
#[wasm_bindgen_test]
fn only_a_changed_row_gets_a_new_key() {
    use home_player_web::keyed_rows;
    let first = keyed_rows(&[], rows());
    let mut changed = rows();
    changed[0].items[0].progress = Some(0.4);
    let next = keyed_rows(&first, changed.clone());
    assert_ne!(next[0].0, first[0].0, "the changed row must be rebuilt");
    assert_eq!(next[0].1, changed[0]);
    assert_eq!(next[1].0, first[1].0, "the unchanged row must keep its key");
    // A row moving to another place is rebuilt, as its cards know their row's index.
    let swapped = vec![rows()[1].clone(), rows()[0].clone()];
    let moved = keyed_rows(&first, swapped);
    assert!(moved.iter().all(|(k, _)| first.iter().all(|(old, _)| old != k)));
}

#[wasm_bindgen_test]
fn rows_deferred_while_a_page_is_open() {
    use home_player_web::transition::Phase;
    use home_player_web::{offer_rows, release_rows, rows_held};
    // The page's picture flies back to its card, which a rebuild would replace.
    assert!(rows_held(&Phase::Idle, true));
    let mut pending = None;
    assert_eq!(offer_rows(&mut pending, rows_held(&Phase::Idle, true), rows()), None);
    assert_eq!(release_rows(&mut pending, rows_held(&Phase::Idle, false)), Some(rows()));
}

#[wasm_bindgen_test]
fn a_page_takes_the_cards_picture_in_the_cards_shape() {
    use home_player_web::card_picture;
    use home_player_web::motion::Rect;
    let wide = Rect { left: 0.0, top: 0.0, width: 400.0, height: 225.0 };
    let tall = Rect { left: 0.0, top: 0.0, width: 250.0, height: 375.0 };
    let landscape = card_picture(Some("b.jpg".into()), wide, false).unwrap();
    assert!(landscape.landscape);
    assert_eq!(landscape.src, "b.jpg");
    assert!(!card_picture(Some("p.jpg".into()), tall, false).unwrap().landscape);
    // A card showing no picture (a plain tile) has none to give.
    assert_eq!(card_picture(None, wide, false), None);
}

/// A box cover on a wide card stays portrait: the page's slot and the launch's
/// flyer would otherwise crop it to a strip.
#[wasm_bindgen_test]
fn a_cover_from_a_wide_card_keeps_its_portrait_slot() {
    use home_player_web::card_picture;
    use home_player_web::motion::Rect;
    let wide = Rect { left: 0.0, top: 0.0, width: 400.0, height: 225.0 };
    assert!(!card_picture(Some("c.jpg".into()), wide, true).unwrap().landscape);
}
