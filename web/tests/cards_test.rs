use home_player_web::components::cards::{card_image_src, LandscapeCard, LandscapeInsetCard};
use home_player_web::model::{Action, ActionType, CardStyle, Item, ItemType};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn item() -> Item {
    Item {
        id: "i".into(),
        title: "T".into(),
        subtitle: None,
        item_type: ItemType::Episode,
        image_url: Some("/proxy/j/Backdrop".into()),
        poster_url: Some("/proxy/j/Primary".into()),
        logo_url: None,
        progress: None,
        metadata: serde_json::Value::Null,
        action: Action { action_type: ActionType::Url, value: "u".into() },
    }
}

fn item_with_progress(p: f64) -> Item {
    Item { progress: Some(p), ..item() }
}

/// Create a detached div, append to body, return it. Caller must remove when done.
fn mount_container() -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc
        .create_element("div")
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    container
}

fn remove_container(container: &web_sys::HtmlElement) {
    let doc = web_sys::window().unwrap().document().unwrap();
    doc.body().unwrap().remove_child(container).unwrap();
}

// ── unit tests (card_image_src helper) ──────────────────────────────────────

#[wasm_bindgen_test]
fn poster_style_uses_poster_url() {
    let src = card_image_src(&item(), &CardStyle::Poster, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Primary");
}

#[wasm_bindgen_test]
fn landscape_style_uses_image_url() {
    let src = card_image_src(&item(), &CardStyle::Landscape, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Backdrop");
}

#[wasm_bindgen_test]
fn landscape_inset_uses_image_url() {
    let src = card_image_src(&item(), &CardStyle::LandscapeInset, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Backdrop");
}

// ── DOM render-and-assert tests ──────────────────────────────────────────────

/// Test 1: img src attribute matches the resolved URL.
#[wasm_bindgen_test]
fn dom_landscape_card_img_src() {
    let container = mount_container();
    let base = "http://base";
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <LandscapeCard item=item() base=base.to_string() focused=false on_click=leptos::Callback::new(|_| {}) />
        }
    });

    let img = container
        .query_selector("img.card-art")
        .unwrap()
        .expect("img.card-art must be present in the rendered LandscapeCard");

    let src = img.get_attribute("src").expect("img must have a src attribute");
    assert_eq!(src, "http://base/proxy/j/Backdrop");

    remove_container(&container);
}

/// Test 2: .progress-fill style width equals 50% when progress=0.5.
#[wasm_bindgen_test]
fn dom_landscape_inset_progress_width() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <LandscapeInsetCard item=item_with_progress(0.5) base="http://b".to_string() focused=false on_click=leptos::Callback::new(|_| {}) />
        }
    });

    let fill = container
        .query_selector(".progress-fill")
        .unwrap()
        .expect(".progress-fill must be present when progress is Some(0.5)");

    let style = fill.get_attribute("style").expect(".progress-fill must have a style attribute");
    // cards.rs emits: style=format!("width:{pct}") where pct = format!("{}%", (p*100.0).round())
    // so for p=0.5 → "width:50%"
    assert_eq!(style, "width:50%");

    remove_container(&container);
}

/// Test 3a: focused=true adds the "focused" class to the card root.
#[wasm_bindgen_test]
fn dom_landscape_card_focused_class_present() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <LandscapeCard item=item() base="http://b".to_string() focused=true on_click=leptos::Callback::new(|_| {}) />
        }
    });

    let root = container
        .query_selector("[data-testid='card-landscape']")
        .unwrap()
        .expect("card-landscape root element must be present");

    let class = root.get_attribute("class").unwrap_or_default();
    assert!(
        class.split_whitespace().any(|c| c == "focused"),
        "expected 'focused' in class list, got: {class:?}"
    );

    remove_container(&container);
}

/// Test 3b: focused=false does NOT include "focused" in the card's class list.
#[wasm_bindgen_test]
fn dom_landscape_card_not_focused_class_absent() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <LandscapeCard item=item() base="http://b".to_string() focused=false on_click=leptos::Callback::new(|_| {}) />
        }
    });

    let root = container
        .query_selector("[data-testid='card-landscape']")
        .unwrap()
        .expect("card-landscape root element must be present");

    let class = root.get_attribute("class").unwrap_or_default();
    assert!(
        !class.split_whitespace().any(|c| c == "focused"),
        "expected 'focused' to be absent from class list, got: {class:?}"
    );

    remove_container(&container);
}

// ── click-to-select ──────────────────────────────────────────────────────────

#[wasm_bindgen_test]
fn dom_landscape_card_click_fires_on_click() {
    use leptos::Callback;
    use std::cell::Cell;
    use std::rc::Rc;

    let container = mount_container();
    let clicked = Rc::new(Cell::new(false));
    let clicked_in = clicked.clone();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <LandscapeCard item=item() base="http://b".to_string() focused=false
                on_click=Callback::new(move |_| clicked_in.set(true)) />
        }
    });

    let card = container
        .query_selector("[data-testid='card-landscape']")
        .unwrap()
        .expect("card must be present")
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    card.click();

    assert!(clicked.get(), "clicking a card must fire on_click");
    remove_container(&container);
}
