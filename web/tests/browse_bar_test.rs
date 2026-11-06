//! The filter bar above a list (Games: Steam, Epic…; Movies: genres) by remote.
//!
//! Up from the top of the list used to land on a Close button and nowhere else,
//! so the filters could only be reached with the pointer.

use home_player_web::components::browse::{self, BarPress, BrowseScreen};
use home_player_web::model::Item;
use home_player_web::nav::{Direction, Focus};
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn mount_games() -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    leptos::mount_to(container.clone(), || {
        let items = create_rw_signal(Vec::<Item>::new());
        let total = create_rw_signal(0usize);
        let focus = create_rw_signal(Focus { row: 0, col: 0, on_hero: false });
        view! {
            // Nothing listens here, so the list fails to load; the bar doesn't need it.
            <BrowseScreen base="http://127.0.0.1:1".to_string() caps=vec![]
                items total focus requests_media=None
                on_activate=Callback::new(|_| {}) />
        }
    });
    container
}

fn focused_label() -> Option<String> {
    let el = web_sys::window()?.document()?.active_element()?;
    el.matches(".browse-chip").ok()?.then(|| el.text_content().unwrap_or_default().trim().to_string())
}

fn active_chip(container: &web_sys::HtmlElement) -> String {
    container
        .query_selector(".browse-chip.active")
        .unwrap()
        .map(|el| el.text_content().unwrap_or_default().trim().to_string())
        .unwrap_or_default()
}

#[wasm_bindgen_test]
fn there_is_no_close_button() {
    let container = mount_games();
    assert!(container.query_selector("[data-testid=browse-close]").unwrap().is_none());
    container.remove();
}

#[wasm_bindgen_test]
fn up_from_the_list_lands_on_the_selected_filter() {
    let container = mount_games();
    assert!(browse::enter_bar(), "the bar must take focus");
    assert_eq!(focused_label().as_deref(), Some("All"));
    container.remove();
}

#[wasm_bindgen_test]
fn left_and_right_move_along_the_filters_and_select_picks_one() {
    let container = mount_games();
    browse::enter_bar();
    assert_eq!(browse::bar_press(Direction::Right), BarPress::Stayed);
    assert_eq!(browse::bar_press(Direction::Right), BarPress::Stayed);
    assert_eq!(focused_label().as_deref(), Some("Epic"));
    browse::bar_press(Direction::Left);
    assert_eq!(focused_label().as_deref(), Some("Steam"));
    browse::bar_press(Direction::Select);
    assert_eq!(active_chip(&container), "Steam");
    // Up has nothing above the filters to go to here, and must not wander.
    browse::bar_press(Direction::Up);
    assert_eq!(focused_label().as_deref(), Some("Steam"));
    container.remove();
}

#[wasm_bindgen_test]
fn coming_back_up_returns_to_the_filter_in_use() {
    let container = mount_games();
    browse::enter_bar();
    browse::bar_press(Direction::Right);
    browse::bar_press(Direction::Select);
    assert_eq!(browse::bar_press(Direction::Down), BarPress::BackToList);
    assert_eq!(focused_label(), None, "Down hands focus back to the list");
    browse::enter_bar();
    assert_eq!(focused_label().as_deref(), Some("Steam"));
    container.remove();
}
