use home_player_web::components::cards::{
    card_image_src, install_progress, request_badge, LandscapeCard, LandscapeInsetCard,
    PosterCard,
};
use home_player_web::model::{Action, ActionType, CardStyle, Item, ItemType};
use leptos::*;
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
            <LandscapeCard item=item() base=base.to_string() focused=Signal::derive(|| false) on_click=leptos::Callback::new(|_| {}) on_hover=Callback::new(|_| {}) />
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
            <LandscapeInsetCard item=item_with_progress(0.5) base="http://b".to_string() focused=Signal::derive(|| false) on_click=leptos::Callback::new(|_| {}) on_hover=Callback::new(|_| {}) />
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

/// Test 3a: focused=Signal::derive(|| true) adds the "focused" class to the card root.
#[wasm_bindgen_test]
fn dom_landscape_card_focused_class_present() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <LandscapeCard item=item() base="http://b".to_string() focused=Signal::derive(|| true) on_click=leptos::Callback::new(|_| {}) on_hover=Callback::new(|_| {}) />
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

/// Test 3b: focused=Signal::derive(|| false) does NOT include "focused" in the card's class list.
#[wasm_bindgen_test]
fn dom_landscape_card_not_focused_class_absent() {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <LandscapeCard item=item() base="http://b".to_string() focused=Signal::derive(|| false) on_click=leptos::Callback::new(|_| {}) on_hover=Callback::new(|_| {}) />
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
            <LandscapeCard item=item() base="http://b".to_string() focused=Signal::derive(|| false)
                on_click=Callback::new(move |_| clicked_in.set(true)) on_hover=Callback::new(|_| {}) />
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

// --- install progress on cards ----------------------------------------------

fn game_with_install(job: &str) -> Item {
    Item {
        item_type: ItemType::Game,
        metadata: serde_json::from_str(&format!(r#"{{"state":"not_installed","install":{job}}}"#))
            .unwrap(),
        ..item()
    }
}

#[wasm_bindgen_test]
fn downloading_card_reports_percent() {
    let item = game_with_install(
        r#"{"job_id":"j1","game_id":"g","state":"downloading","percent":42.5}"#,
    );
    let (label, fraction) = install_progress(&item).expect("progress");
    assert_eq!(label, "Installing 42%");
    assert_eq!(fraction, Some(0.425));
}

#[wasm_bindgen_test]
fn verifying_card_says_so() {
    let item = game_with_install(
        r#"{"job_id":"j1","game_id":"g","state":"verifying","percent":99.0}"#,
    );
    assert_eq!(install_progress(&item).unwrap().0, "Verifying 99%");
}

#[wasm_bindgen_test]
fn queued_card_has_a_label_but_no_bar() {
    let item = game_with_install(r#"{"job_id":"j1","game_id":"g","state":"queued"}"#);
    let (label, fraction) = install_progress(&item).expect("progress");
    assert_eq!(label, "Queued");
    assert_eq!(fraction, None);
}

#[wasm_bindgen_test]
fn unparseable_progress_still_shows_that_it_is_running() {
    // Installer output format drift leaves percent None; the card must still
    // say something is happening rather than look idle.
    let item = game_with_install(r#"{"job_id":"j1","game_id":"g","state":"downloading"}"#);
    let (label, fraction) = install_progress(&item).expect("progress");
    assert_eq!(label, "Installing");
    assert_eq!(fraction, None);
}

#[wasm_bindgen_test]
fn failed_install_is_surfaced_on_the_card() {
    let item = game_with_install(
        r#"{"job_id":"j1","game_id":"g","state":"failed","reason":"Steam login expired"}"#,
    );
    assert_eq!(install_progress(&item).unwrap().0, "Install failed");
}

#[wasm_bindgen_test]
fn idle_game_has_no_install_progress() {
    let item = Item { item_type: ItemType::Game, ..item() };
    assert!(install_progress(&item).is_none());
}

#[wasm_bindgen_test]
fn done_install_is_not_shown_as_running() {
    let item = game_with_install(r#"{"job_id":"j1","game_id":"g","state":"done"}"#);
    assert!(install_progress(&item).is_none());
}

#[wasm_bindgen_test]
fn card_renders_the_install_badge_and_bar() {
    let item = game_with_install(
        r#"{"job_id":"j1","game_id":"g","state":"downloading","percent":50.0}"#,
    );
    mount_to_body(move || {
        view! { <LandscapeInsetCard item=item base="".to_string() focused=Signal::derive(|| false)
                                    on_click=Callback::new(|_| {})  on_hover=Callback::new(|_| {}) /> }
    });
    let doc = leptos::document();
    let badge = doc.query_selector(".install-badge").unwrap().expect("badge");
    assert!(badge.text_content().unwrap().contains("Installing"));
    assert!(doc.query_selector(".progress-fill").unwrap().is_some());
}

// --- hover moves selection --------------------------------------------------

#[wasm_bindgen_test]
fn hovering_a_card_fires_on_hover() {
    // Pointer users expect the highlight to follow the mouse; before this the
    // card only responded to clicks.
    use std::cell::Cell;
    use std::rc::Rc;

    let hovered = Rc::new(Cell::new(false));
    let hovered_in = hovered.clone();
    let container = {
        use wasm_bindgen::JsCast;
        let doc = leptos::document();
        let c = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
        doc.body().unwrap().append_child(&c).unwrap();
        c
    };
    leptos::mount_to(container.clone(), move || {
        view! {
            <LandscapeCard item=item() base="http://b".to_string()
                focused=Signal::derive(|| false)
                on_click=Callback::new(|_| {})
                on_hover=Callback::new(move |_| hovered_in.set(true)) />
        }
    });

    let card = container
        .query_selector("[data-testid=card-landscape]")
        .unwrap()
        .expect("card")
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    let evt = web_sys::MouseEvent::new("mouseenter").unwrap();
    card.dispatch_event(&evt).unwrap();

    assert!(hovered.get(), "mouseenter must move selection");
    container.remove();
}

#[wasm_bindgen_test]
fn focus_class_follows_the_signal_without_remounting() {
    // The card must react to focus in place. Re-rendering the list instead
    // recreated every card, which reset each row's scrollLeft and made the
    // smooth scroll animate from the far left of the row.
    use wasm_bindgen::JsCast;
    let focused = create_rw_signal(false);
    let doc = leptos::document();
    let container = doc
        .create_element("div")
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    doc.body().unwrap().append_child(&container).unwrap();

    leptos::mount_to(container.clone(), move || {
        view! {
            <LandscapeCard item=item() base="http://b".to_string()
                focused=Signal::derive(move || focused.get())
                on_click=Callback::new(|_| {})
                on_hover=Callback::new(|_| {}) />
        }
    });

    let card = container.query_selector("[data-testid=card-landscape]").unwrap().unwrap();
    assert!(!card.class_name().contains("focused"));

    focused.set(true);
    // Same element, updated class — not a replacement node.
    let after = container.query_selector("[data-testid=card-landscape]").unwrap().unwrap();
    assert!(after.class_name().contains("focused"));
    assert!(card.is_same_node(Some(&after)), "card must not be remounted");
    container.remove();
}

// --- request badges ---------------------------------------------------------

fn upcoming_with(state: Option<&str>, extra: &str) -> Item {
    let meta = match state {
        Some(s) => format!(r#"{{"request_state":"{s}"{extra}}}"#),
        None => format!(r#"{{{}}}"#, extra.trim_start_matches(',')),
    };
    Item {
        item_type: ItemType::Upcoming,
        metadata: serde_json::from_str(&meta).unwrap(),
        ..item()
    }
}

#[wasm_bindgen_test]
fn each_request_state_has_its_own_badge() {
    assert_eq!(request_badge(&upcoming_with(Some("requested"), "")), Some("Requested"));
    assert_eq!(request_badge(&upcoming_with(Some("approved"), "")), Some("Approved"));
    assert_eq!(request_badge(&upcoming_with(Some("downloading"), "")), Some("Downloading"));
    assert_eq!(request_badge(&upcoming_with(Some("available"), "")), Some("Now available"));
}

#[wasm_bindgen_test]
fn arrived_reads_differently_from_merely_approved() {
    // The whole point of the row: you can tell what you can watch now.
    assert_ne!(
        request_badge(&upcoming_with(Some("available"), "")),
        request_badge(&upcoming_with(Some("approved"), ""))
    );
}

#[wasm_bindgen_test]
fn an_item_with_no_request_state_has_no_request_badge() {
    assert_eq!(request_badge(&upcoming_with(None, r#""status":"pending""#)), None);
}

#[wasm_bindgen_test]
fn an_unknown_state_yields_no_badge_rather_than_a_wrong_one() {
    assert_eq!(request_badge(&upcoming_with(Some("teleporting"), "")), None);
}

#[wasm_bindgen_test]
fn the_request_badge_wins_over_the_calendar_date() {
    // "Now available" beats a release date that has already passed.
    let item = upcoming_with(Some("available"), r#","air_date":"2026-06-24""#);
    mount_to_body(move || {
        view! { <LandscapeCard item base="".to_string() focused=Signal::derive(|| false)
                               on_click=Callback::new(|_| {})
                               on_hover=Callback::new(|_| {}) /> }
    });
    let badge = leptos::document().query_selector(".badge").unwrap().expect("badge");
    assert_eq!(badge.text_content().unwrap(), "Now available");
}

#[wasm_bindgen_test]
fn poster_cards_show_badges_too() {
    // The upcoming rows are poster-styled, so a badge that only rendered on
    // landscape cards was invisible exactly where it mattered.
    let item = upcoming_with(Some("downloading"), "");
    mount_to_body(move || {
        view! { <PosterCard item base="".to_string() focused=Signal::derive(|| false)
                            on_click=Callback::new(|_| {})
                            on_hover=Callback::new(|_| {}) /> }
    });
    let card = leptos::document()
        .query_selector("[data-testid=card-poster] .badge")
        .unwrap()
        .expect("poster cards must render badges");
    assert_eq!(card.text_content().unwrap(), "Downloading");
}

#[wasm_bindgen_test]
fn an_unrequested_calendar_entry_badges_its_date() {
    // Not Radarr's internal word "pending", which reads as noise beside
    // "Downloading" on the neighbouring card.
    let item = upcoming_with(None, r#""status":"pending","expected_at":"2026-08-11""#);
    assert_eq!(badge_of(&item).as_deref(), Some("2026-08-11"));
}

#[wasm_bindgen_test]
fn a_downloaded_calendar_entry_reads_as_available() {
    // The composer drops watched ones, so whatever is left is here to watch —
    // and should say so in the same words the requested path uses.
    let item = upcoming_with(None, r#""status":"downloaded""#);
    assert_eq!(badge_of(&item).as_deref(), Some("Now available"));
}

#[wasm_bindgen_test]
fn a_request_state_still_beats_the_calendar_date() {
    let item = upcoming_with(Some("downloading"), r#","expected_at":"2027-03-11""#);
    assert_eq!(badge_of(&item).as_deref(), Some("Downloading"));
}

/// Render a card and read whatever badge it shows.
fn badge_of(item: &Item) -> Option<String> {
    let item = item.clone();
    mount_to_body(move || {
        view! { <PosterCard item base="".to_string() focused=Signal::derive(|| false)
                            on_click=Callback::new(|_| {})
                            on_hover=Callback::new(|_| {}) /> }
    });
    let cards = leptos::document().query_selector_all("[data-testid=card-poster]").unwrap();
    let last = cards.item(cards.length() - 1).unwrap();
    let el = last.dyn_ref::<web_sys::Element>().unwrap();
    el.query_selector(".badge").unwrap().and_then(|b| b.text_content())
}
