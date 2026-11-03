use home_player_web::components::alpha_rail::{
    current_letter, rail_labels, scroll_to_show, AlphaRail, Letters,
};
use leptos::*;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn letters(pairs: &[(&str, usize)]) -> Letters {
    pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

fn mount(
    start: Letters,
    at: usize,
) -> (web_sys::HtmlElement, RwSignal<Letters>, RwSignal<usize>, Rc<RefCell<Vec<usize>>>) {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container =
        doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();

    let list = create_rw_signal(start);
    let position = create_rw_signal(at);
    let jumps = Rc::new(RefCell::new(Vec::new()));
    let log = jumps.clone();
    leptos::mount_to(container.clone(), move || {
        view! {
            <AlphaRail letters=list position=position
                       on_jump=Callback::new(move |i: usize| log.borrow_mut().push(i)) />
        }
    });
    (container, list, position, jumps)
}

fn button(container: &web_sys::HtmlElement, label: &str) -> web_sys::HtmlElement {
    container
        .query_selector(&format!(r#"[data-nav="{label}"]"#))
        .unwrap()
        .unwrap_or_else(|| panic!("no button for {label}"))
        .dyn_into()
        .unwrap()
}

fn highlighted(container: &web_sys::HtmlElement) -> Vec<String> {
    let found = container.query_selector_all(".alpha-rail-letter.current").unwrap();
    (0..found.length())
        .map(|i| found.item(i).unwrap().text_content().unwrap())
        .collect()
}

// --- which letter a position is in ------------------------------------------

#[wasm_bindgen_test]
fn a_position_belongs_to_the_last_letter_that_starts_at_or_before_it() {
    let l = letters(&[("#", 0), ("A", 3), ("C", 21)]);
    assert_eq!(current_letter(&l, 0).as_deref(), Some("#"));
    assert_eq!(current_letter(&l, 2).as_deref(), Some("#"));
    assert_eq!(current_letter(&l, 3).as_deref(), Some("A"));
    assert_eq!(current_letter(&l, 20).as_deref(), Some("A"));
    assert_eq!(current_letter(&l, 21).as_deref(), Some("C"));
    assert_eq!(current_letter(&l, 999).as_deref(), Some("C"));
}

#[wasm_bindgen_test]
fn no_letters_means_no_current_letter() {
    assert_eq!(current_letter(&Letters::new(), 0), None);
}

#[wasm_bindgen_test]
fn the_rail_runs_from_symbols_through_the_alphabet() {
    let labels = rail_labels();
    assert_eq!(labels.first().map(String::as_str), Some("#"));
    assert_eq!(labels.get(1).map(String::as_str), Some("A"));
    assert_eq!(labels.last().map(String::as_str), Some("Z"));
    assert_eq!(labels.len(), 27);
}

// --- keeping the highlighted letter in sight --------------------------------

#[wasm_bindgen_test]
fn a_letter_already_in_sight_does_not_scroll_the_rail() {
    assert_eq!(scroll_to_show(100.0, 30.0, 0.0, 500.0), None);
}

#[wasm_bindgen_test]
fn a_letter_below_the_fold_scrolls_it_up_with_a_neighbour_showing() {
    // Letter spans 600-630, 500 tall view: one letter of slack below it.
    assert_eq!(scroll_to_show(600.0, 30.0, 0.0, 500.0), Some(160.0));
}

#[wasm_bindgen_test]
fn a_letter_above_the_fold_scrolls_it_down_with_a_neighbour_showing() {
    assert_eq!(scroll_to_show(100.0, 30.0, 300.0, 500.0), Some(70.0));
}

// --- the component ----------------------------------------------------------

#[wasm_bindgen_test]
fn letters_without_titles_are_disabled_and_those_with_titles_are_not() {
    let (c, _, _, _) = mount(letters(&[("A", 0), ("Z", 200)]), 0);
    assert!(!button(&c, "A").has_attribute("disabled"));
    assert!(!button(&c, "Z").has_attribute("disabled"), "unloaded letters are still selectable");
    assert!(button(&c, "B").has_attribute("disabled"));
}

#[wasm_bindgen_test]
fn choosing_a_letter_reports_where_it_starts() {
    let (c, _, _, jumps) = mount(letters(&[("A", 0), ("Z", 200)]), 0);
    button(&c, "Z").click();
    assert_eq!(*jumps.borrow(), vec![200]);
}

#[wasm_bindgen_test]
fn the_symbol_entry_only_shows_when_there_are_such_titles() {
    let (c, list, _, _) = mount(letters(&[("A", 0)]), 0);
    assert!(button(&c, "#").has_attribute("disabled"));
    assert!(button(&c, "#").class_list().contains("absent"));
    list.set(letters(&[("#", 0), ("A", 5)]));
    assert!(!button(&c, "#").has_attribute("disabled"));
    assert!(!button(&c, "#").class_list().contains("absent"));
}

#[wasm_bindgen_test]
fn the_highlight_follows_the_position() {
    let (c, _, position, _) = mount(letters(&[("A", 0), ("D", 40), ("Z", 200)]), 0);
    assert_eq!(highlighted(&c), vec!["A"]);
    position.set(45);
    assert_eq!(highlighted(&c), vec!["D"]);
    position.set(250);
    assert_eq!(highlighted(&c), vec!["Z"]);
    assert_eq!(button(&c, "Z").get_attribute("aria-current").as_deref(), Some("true"));
    assert!(!button(&c, "A").has_attribute("aria-current"));
}

#[wasm_bindgen_test]
fn new_pages_arriving_do_not_rebuild_the_buttons() {
    // The remote's focus lives on one of these; replacing it mid-browse would
    // silently throw the user out of the rail.
    let (c, list, _, _) = mount(letters(&[("A", 0), ("Z", 200)]), 0);
    let before = button(&c, "Z");
    list.set(letters(&[("A", 0), ("Z", 200)]));
    assert!(before.is_same_node(Some(&button(&c, "Z"))));
}

#[wasm_bindgen_test]
fn the_rail_is_hidden_when_a_list_has_no_letters() {
    let (c, list, _, _) = mount(Letters::new(), 0);
    let rail: web_sys::HtmlElement =
        c.query_selector(".alpha-rail").unwrap().unwrap().dyn_into().unwrap();
    assert_eq!(rail.style().get_property_value("display").unwrap(), "none");
    list.set(letters(&[("A", 0)]));
    assert_eq!(rail.style().get_property_value("display").unwrap(), "");
}

#[wasm_bindgen_test]
fn the_rail_opts_out_of_edge_scrolling() {
    let (c, _, _, _) = mount(letters(&[("A", 0)]), 0);
    assert!(c.query_selector(".alpha-rail[data-no-edge-scroll]").unwrap().is_some());
}

#[wasm_bindgen_test]
fn choosing_a_letter_hands_focus_back_to_the_list() {
    let (c, _, _, _) = mount(letters(&[("A", 0), ("Z", 200)]), 0);
    let z = button(&c, "Z");
    z.focus().unwrap();
    z.click();
    let doc = web_sys::window().unwrap().document().unwrap();
    assert!(!doc.active_element().map(|e| e.is_same_node(Some(&z))).unwrap_or(false));
}
