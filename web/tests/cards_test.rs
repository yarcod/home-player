use home_player_web::components::cards::{
    current_download, download_badge, download_phase, subtitle_line,
    card_image_src, install_progress, request_badge_at, ring_phase, RingPhase, LandscapeCard, LandscapeInsetCard,
    PosterCard,
};
use home_player_web::model::{Action, ActionType, CardStyle, Download, InstallJob, Item, ItemType};
use std::collections::HashMap;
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
    home_player_web::i18n::set_language("en");
    let src = card_image_src(&item(), &CardStyle::Poster, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Primary");
}

#[wasm_bindgen_test]
fn landscape_style_uses_image_url() {
    home_player_web::i18n::set_language("en");
    let src = card_image_src(&item(), &CardStyle::Landscape, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Backdrop");
}

#[wasm_bindgen_test]
fn landscape_inset_uses_image_url() {
    home_player_web::i18n::set_language("en");
    let src = card_image_src(&item(), &CardStyle::LandscapeInset, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Backdrop");
}

// ── DOM render-and-assert tests ──────────────────────────────────────────────

/// Test 1: img src attribute matches the resolved URL.
#[wasm_bindgen_test]
fn dom_landscape_card_img_src() {
    home_player_web::i18n::set_language("en");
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
    home_player_web::i18n::set_language("en");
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
    home_player_web::i18n::set_language("en");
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
    home_player_web::i18n::set_language("en");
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
    home_player_web::i18n::set_language("en");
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
    home_player_web::i18n::set_language("en");
    let item = game_with_install(
        r#"{"job_id":"j1","game_id":"g","state":"downloading","percent":42.5}"#,
    );
    let (label, fraction) = install_progress(&item).expect("progress");
    assert_eq!(label, "Installing 42%");
    assert_eq!(fraction, Some(0.425));
}

#[wasm_bindgen_test]
fn verifying_card_says_so() {
    home_player_web::i18n::set_language("en");
    let item = game_with_install(
        r#"{"job_id":"j1","game_id":"g","state":"verifying","percent":99.0}"#,
    );
    assert_eq!(install_progress(&item).unwrap().0, "Verifying 99%");
}

#[wasm_bindgen_test]
fn queued_card_has_a_label_but_no_bar() {
    home_player_web::i18n::set_language("en");
    let item = game_with_install(r#"{"job_id":"j1","game_id":"g","state":"queued"}"#);
    let (label, fraction) = install_progress(&item).expect("progress");
    assert_eq!(label, "Queued");
    assert_eq!(fraction, None);
}

#[wasm_bindgen_test]
fn unparseable_progress_still_shows_that_it_is_running() {
    home_player_web::i18n::set_language("en");
    // Installer output format drift leaves percent None; the card must still
    // say something is happening rather than look idle.
    let item = game_with_install(r#"{"job_id":"j1","game_id":"g","state":"downloading"}"#);
    let (label, fraction) = install_progress(&item).expect("progress");
    assert_eq!(label, "Installing");
    assert_eq!(fraction, None);
}

#[wasm_bindgen_test]
fn failed_install_is_surfaced_on_the_card() {
    home_player_web::i18n::set_language("en");
    let item = game_with_install(
        r#"{"job_id":"j1","game_id":"g","state":"failed","reason":"Steam login expired"}"#,
    );
    assert_eq!(install_progress(&item).unwrap().0, "Install failed");
}

#[wasm_bindgen_test]
fn idle_game_has_no_install_progress() {
    home_player_web::i18n::set_language("en");
    let item = Item { item_type: ItemType::Game, ..item() };
    assert!(install_progress(&item).is_none());
}

#[wasm_bindgen_test]
fn done_install_is_not_shown_as_running() {
    home_player_web::i18n::set_language("en");
    let item = game_with_install(r#"{"job_id":"j1","game_id":"g","state":"done"}"#);
    assert!(install_progress(&item).is_none());
}

#[wasm_bindgen_test]
fn card_renders_the_install_badge_and_bar() {
    home_player_web::i18n::set_language("en");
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
    assert!(doc.query_selector(".install-ring").unwrap().is_some());
}

// A positioned element paints over earlier positioned siblings, and the caption
// is a near-opaque gradient: a bar ahead of it in the card is darkened to almost
// nothing, which is what the focus ring beside it then drowned out entirely.
fn assert_bar_follows(doc: &web_sys::Document, cover: &str) {
    assert!(
        doc.query_selector(&format!("{cover} ~ .progress")).unwrap().is_some(),
        "the bar must come after {cover} so it paints on top"
    );
    assert!(doc.query_selector(&format!(".progress ~ {cover}")).unwrap().is_none());
}

#[wasm_bindgen_test]
fn resume_bar_paints_over_the_caption() {
    home_player_web::i18n::set_language("en");
    mount_to_body(|| {
        view! { <LandscapeInsetCard item=item_with_progress(0.5) base="".to_string() focused=Signal::derive(|| false)
                                    on_click=Callback::new(|_| {}) on_hover=Callback::new(|_| {}) /> }
    });
    assert_bar_follows(&leptos::document(), ".card-caption");
}

// --- hover moves selection --------------------------------------------------

#[wasm_bindgen_test]
fn hovering_a_card_fires_on_hover() {
    home_player_web::i18n::set_language("en");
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
    home_player_web::i18n::set_language("en");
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

const TODAY: &str = "2026-08-18";

#[wasm_bindgen_test]
fn a_release_still_in_the_future_shows_its_date() {
    home_player_web::i18n::set_language("en");
    // Seerr calls a request "processing" the moment it hands it to Radarr.
    // For a 2027 film that means nothing is happening, so "Downloading" is a
    // lie; the date is the only true thing we know.
    let item = upcoming_with(Some("downloading"), r#","expected_at":"2027-03-11""#);
    assert_eq!(request_badge_at(&item, TODAY).as_deref(), Some("Mar 11, 2027"));
}

#[wasm_bindgen_test]
fn a_released_title_being_fetched_says_downloading() {
    home_player_web::i18n::set_language("en");
    let item = upcoming_with(Some("downloading"), r#","expected_at":"2026-01-01""#);
    assert_eq!(request_badge_at(&item, TODAY).as_deref(), Some("Downloading"));
}

#[wasm_bindgen_test]
fn due_but_not_found_says_searching() {
    home_player_web::i18n::set_language("en");
    // The Minions case: out, wanted, and nothing on the indexers. The only
    // state where something might genuinely be wrong.
    let item = upcoming_with(Some("searching"), r#","expected_at":"2026-08-11""#);
    assert_eq!(request_badge_at(&item, TODAY).as_deref(), Some("Searching…"));
}

#[wasm_bindgen_test]
fn available_outranks_everything_including_a_future_date() {
    home_player_web::i18n::set_language("en");
    let item = upcoming_with(Some("available"), r#","expected_at":"2027-03-11""#);
    assert_eq!(request_badge_at(&item, TODAY).as_deref(), Some("Now available"));
}

#[wasm_bindgen_test]
fn a_pending_request_reads_as_requested() {
    home_player_web::i18n::set_language("en");
    let item = upcoming_with(Some("requested"), "");
    assert_eq!(request_badge_at(&item, TODAY).as_deref(), Some("Requested"));
}

#[wasm_bindgen_test]
fn an_approved_request_with_no_date_reads_as_approved() {
    home_player_web::i18n::set_language("en");
    let item = upcoming_with(Some("approved"), "");
    assert_eq!(request_badge_at(&item, TODAY).as_deref(), Some("Approved"));
}

#[wasm_bindgen_test]
fn a_bare_calendar_entry_shows_its_date() {
    home_player_web::i18n::set_language("en");
    let item = upcoming_with(None, r#""expected_at":"2026-09-01""#);
    assert_eq!(request_badge_at(&item, TODAY).as_deref(), Some("Sep 1, 2026"));
}

#[wasm_bindgen_test]
fn today_counts_as_released_not_upcoming() {
    home_player_web::i18n::set_language("en");
    let item = upcoming_with(Some("searching"), r#","expected_at":"2026-08-18""#);
    assert_eq!(request_badge_at(&item, TODAY).as_deref(), Some("Searching…"));
}

#[wasm_bindgen_test]
fn nothing_known_yields_no_badge() {
    home_player_web::i18n::set_language("en");
    assert_eq!(request_badge_at(&upcoming_with(None, ""), TODAY), None);
}

#[wasm_bindgen_test]
fn poster_cards_show_badges_too() {
    home_player_web::i18n::set_language("en");
    // The upcoming rows are poster-styled, so a badge that only rendered on
    // landscape cards was invisible exactly where it mattered.
    let item = upcoming_with(Some("searching"), r#","expected_at":"2026-01-01""#);
    mount_to_body(move || {
        view! { <PosterCard item base="".to_string() focused=Signal::derive(|| false)
                            on_click=Callback::new(|_| {})
                            on_hover=Callback::new(|_| {}) /> }
    });
    let badge = leptos::document()
        .query_selector("[data-testid=card-poster] .badge")
        .unwrap()
        .expect("poster cards must render badges");
    assert_eq!(badge.text_content().unwrap(), "Searching…");
}

// --- the arrival send-off ---------------------------------------------------

fn arrived_item() -> Item {
    Item {
        item_type: ItemType::Upcoming,
        metadata: serde_json::json!({
            "request_state": "available",
            "arrival": "celebrate",
            "arrival_key": "tmdb:1315772",
        }),
        ..item()
    }
}

#[wasm_bindgen_test]
fn an_arrival_gets_the_celebrating_class() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let item = arrived_item();
    mount_to(container.clone(), move || {
        view! { <PosterCard item base="".to_string() focused=Signal::derive(|| false)
                            on_click=Callback::new(|_| ()) on_hover=Callback::new(|_| ()) /> }
    });
    let card = container.query_selector(".card.poster").unwrap().unwrap();
    assert!(card.class_name().contains("celebrating"), "got {}", card.class_name());
    remove_container(&container);
}

#[wasm_bindgen_test]
fn an_ordinary_card_does_not_celebrate() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let item = Item { item_type: ItemType::Upcoming, ..item() };
    mount_to(container.clone(), move || {
        view! { <PosterCard item base="".to_string() focused=Signal::derive(|| false)
                            on_click=Callback::new(|_| ()) on_hover=Callback::new(|_| ()) /> }
    });
    let card = container.query_selector(".card.poster").unwrap().unwrap();
    assert!(!card.class_name().contains("celebrating"));
    remove_container(&container);
}

#[wasm_bindgen_test]
fn only_the_collapse_ends_the_send_off() {
    home_player_web::i18n::set_language("en");
    use home_player_web::components::cards::ends_the_send_off;
    // The halo and the collapse each raise animationend; reporting on the
    // halo would retire the title while the card is still on screen.
    assert!(ends_the_send_off("arrival-collapse"));
    assert!(!ends_the_send_off("arrival-halo"));
    assert!(!ends_the_send_off(""));
}

// ── art that won't load ──────────────────────────────────────────────────────

fn mount_card(style: CardStyle, item: Item, base: &str) -> web_sys::HtmlElement {
    let container = mount_container();
    let base = base.to_string();
    mount_to(container.clone(), move || {
        let focused = Signal::derive(|| false);
        let on_click = Callback::new(|_| ());
        let on_hover = Callback::new(|_| ());
        match style {
            CardStyle::Landscape => view! { <LandscapeCard item base focused on_click on_hover /> }.into_view(),
            CardStyle::LandscapeInset => view! { <LandscapeInsetCard item base focused on_click on_hover /> }.into_view(),
            CardStyle::Poster => view! { <PosterCard item base focused on_click on_hover /> }.into_view(),
        }
    });
    container
}

fn assert_title_tile(container: &web_sys::HtmlElement) {
    assert!(
        container.query_selector("img").unwrap().is_none(),
        "an image that can't load must leave the page, or it paints a broken-image icon"
    );
    assert!(container.query_selector("[data-testid=card-art-tile]").unwrap().is_some());
    let title = container.query_selector(".card-title").unwrap().unwrap();
    assert_eq!(title.text_content().unwrap(), "T");
}

#[wasm_bindgen_test]
fn every_card_style_falls_back_to_a_title_tile() {
    home_player_web::i18n::set_language("en");
    for style in [CardStyle::Landscape, CardStyle::LandscapeInset, CardStyle::Poster] {
        let container = mount_card(style, item(), "http://b");
        assert!(
            container.query_selector("[data-testid=card-art-tile]").unwrap().is_none(),
            "no tile while the art may still load"
        );
        let img = container.query_selector("img.card-art").unwrap().unwrap();
        img.dispatch_event(&web_sys::Event::new("error").unwrap()).unwrap();
        assert_title_tile(&container);
        remove_container(&container);
    }
}

/// The browse grid is made of PosterCards, so this is its failure too.
#[wasm_bindgen_test]
async fn an_image_the_backend_cannot_serve_becomes_a_title_tile() {
    home_player_web::i18n::set_language("en");
    // Nothing listens here: a real load failure rather than a synthetic event.
    let container = mount_card(CardStyle::Poster, item(), "http://127.0.0.1:1");
    for _ in 0..50 {
        if container.query_selector("img").unwrap().is_none() {
            break;
        }
        gloo_timers::future::TimeoutFuture::new(100).await;
    }
    assert_title_tile(&container);
    remove_container(&container);
}

#[wasm_bindgen_test]
fn a_card_with_no_art_at_all_looks_the_same() {
    home_player_web::i18n::set_language("en");
    let bare = Item { image_url: None, poster_url: None, ..item() };
    let container = mount_card(CardStyle::Poster, bare, "http://b");
    assert_title_tile(&container);
    remove_container(&container);
}

// ── focus motion (asserted against the stylesheet source; tests don't load it) ──

fn card_rule() -> String {
    const SCSS: &str = include_str!("../styles/app.scss");
    let rule = SCSS.split("\n.card {").nth(1).expect("a .card rule must exist");
    rule.split('}').next().unwrap().to_string()
}

/// With compositing on, WebKit gave the cards around focus a layer of their own
/// when focus moved and took it away after; a new layer is blank until painted,
/// so neighbouring cards vanished for a moment. Every card keeps its layer.
#[wasm_bindgen_test]
fn every_card_keeps_its_own_layer() {
    home_player_web::i18n::set_language("en");
    assert!(card_rule().contains("will-change: transform"), "got: {}", card_rule());
}

/// Only the transform animates. An animated ring repaints the card every frame
/// of the move, and a repainting card showed one tile of itself at a time.
#[wasm_bindgen_test]
fn only_the_cards_transform_is_animated() {
    home_player_web::i18n::set_language("en");
    let rule = card_rule();
    let transition = rule
        .split("transition:")
        .nth(1)
        .and_then(|t| t.split(';').next())
        .expect("a card transition");
    assert_eq!(transition.trim(), "transform .18s ease");
}

/// The ring appearing in the same frame as the grow changed the layer's bounds.
/// Same geometry at rest, only its colours change on focus.
#[wasm_bindgen_test]
fn the_ring_is_always_there_and_only_changes_colour() {
    home_player_web::i18n::set_language("en");
    let at_rest = card_rule();
    assert!(at_rest.contains("box-shadow: 0 0 0 .3rem transparent, 0 0 0 .8rem transparent, 0 1rem 3.2rem .2rem transparent"), "got: {at_rest}");
}

// --- rainbow install ring ---------------------------------------------------

fn job(state: &str, percent: Option<f64>) -> InstallJob {
    InstallJob {
        job_id: "j".into(),
        game_id: "g".into(),
        state: state.into(),
        percent,
        bytes_done: None,
        bytes_total: None,
        eta: None,
        reason: None,
        cancellable: true,
    }
}

#[wasm_bindgen_test]
fn ring_phase_follows_the_job() {
    home_player_web::i18n::set_language("en");
    assert_eq!(ring_phase(&job("queued", None)), Some(RingPhase::Queued));
    assert_eq!(ring_phase(&job("downloading", Some(42.0))), Some(RingPhase::Filling(0.42)));
    assert_eq!(ring_phase(&job("downloading", None)), Some(RingPhase::Spinning));
    assert_eq!(ring_phase(&job("verifying", Some(10.0))), Some(RingPhase::Verifying));
    for s in ["failed", "cancelled", "interrupted", "done"] {
        assert_eq!(ring_phase(&job(s, Some(50.0))), None, "{s}");
    }
}

fn mount_ring_card(id: &str, initial: Option<InstallJob>) -> (web_sys::Element, RwSignal<HashMap<String, InstallJob>>) {
    let doc = leptos::document();
    let host = doc.create_element("div").unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let installs = RwSignal::new(HashMap::new());
    if let Some(j) = initial {
        installs.update(|m| { m.insert(id.to_string(), j); });
    }
    let item = Item { id: id.into(), ..game_with_install(r#"{"job_id":"j","game_id":"g","state":"queued"}"#) };
    leptos::mount_to(host.clone().unchecked_into(), move || {
        provide_context(installs);
        view! { <LandscapeInsetCard item=item base="".to_string() focused=Signal::derive(|| false)
                                    on_click=Callback::new(|_| {}) on_hover=Callback::new(|_| {}) /> }
    });
    (host, installs)
}

async fn settle() {
    gloo_timers::future::TimeoutFuture::new(50).await;
}

#[wasm_bindgen_test]
async fn ring_shows_percent_in_place_and_replaces_the_bar() {
    home_player_web::i18n::set_language("en");
    let (host, installs) = mount_ring_card("ring1", Some(job("downloading", Some(42.0))));
    settle().await;
    let ring = host.query_selector(".install-ring").unwrap().expect("ring");
    assert!(ring.get_attribute("style").unwrap().contains("--p:42"));
    assert!(host.query_selector(".progress").unwrap().is_none());
    let glow = host.query_selector(".install-ring > .install-glow").unwrap().expect("glow child");
    assert!(host.query_selector(".install-badge").unwrap().unwrap()
        .text_content().unwrap().contains("Installing 42%"));
    installs.update(|m| { m.insert("ring1".into(), job("downloading", Some(57.0))); });
    settle().await;
    assert!(ring.get_attribute("style").unwrap().contains("--p:57"), "same element updated");
    assert!(ring.is_connected());
    assert!(glow.is_connected(), "glow not recreated");
    assert!(host.query_selector(".install-trail").unwrap().is_some(), "filling glows along the rest of the lap");
}

#[wasm_bindgen_test]
async fn finishing_an_install_blooms_the_ring() {
    home_player_web::i18n::set_language("en");
    let (host, installs) = mount_ring_card("ring2", Some(job("downloading", Some(99.0))));
    settle().await;
    installs.update(|m| { m.insert("ring2".into(), job("done", Some(100.0))); });
    settle().await;
    assert!(host.query_selector(".install-ring.bloom").unwrap().is_some());
}

#[wasm_bindgen_test]
async fn a_card_mounted_already_done_has_no_ring() {
    home_player_web::i18n::set_language("en");
    let (host, _) = mount_ring_card("ring3", Some(job("done", Some(100.0))));
    settle().await;
    assert!(host.query_selector(".install-ring").unwrap().is_none());
}

// ── box art on landscape cards ──────────────────────────────────────────────

fn game(has_backdrop: bool) -> Item {
    Item {
        item_type: ItemType::Game,
        metadata: serde_json::json!({ "has_backdrop": has_backdrop }),
        ..item()
    }
}

fn mount_inset(item: Item) -> web_sys::HtmlElement {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <LandscapeInsetCard item=item base="http://b".to_string() focused=Signal::derive(|| false) on_click=leptos::Callback::new(|_| {}) on_hover=Callback::new(|_| {}) />
        }
    });
    container
}

#[wasm_bindgen_test]
fn box_art_only_game_gets_boxart_class() {
    home_player_web::i18n::set_language("en");
    let c = mount_inset(game(false));
    assert!(c.query_selector(".card-art.boxart").unwrap().is_some());
    remove_container(&c);
}

#[wasm_bindgen_test]
fn game_with_backdrop_has_no_boxart_class() {
    home_player_web::i18n::set_language("en");
    let c = mount_inset(game(true));
    assert!(c.query_selector(".card-art.boxart").unwrap().is_none());
    remove_container(&c);
}

/// A card fed live by the install map, as on the homescreen.
fn mount_installing(installs: RwSignal<HashMap<String, InstallJob>>) -> web_sys::HtmlElement {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        provide_context(installs);
        let item = Item { id: "g".into(), ..game(false) };
        leptos::view! {
            <LandscapeInsetCard item=item base="http://b".to_string() focused=Signal::derive(|| false)
                on_click=leptos::Callback::new(|_| {}) on_hover=Callback::new(|_| {}) />
        }
    });
    container
}

fn install_job(job_id: &str, state: &str, percent: Option<f64>) -> InstallJob {
    serde_json::from_value(serde_json::json!({
        "job_id": job_id, "game_id": "g", "state": state, "percent": percent,
    }))
    .unwrap()
}

fn ring_percent(c: &web_sys::HtmlElement) -> String {
    c.query_selector(".install-ring").unwrap().unwrap().get_attribute("style").unwrap()
}

#[wasm_bindgen_test]
async fn the_ring_never_runs_backwards_on_a_lower_percent() {
    home_player_web::i18n::set_language("en");
    use gloo_timers::future::TimeoutFuture;
    let installs = create_rw_signal(HashMap::<String, InstallJob>::new());
    let c = mount_installing(installs);
    let set = move |state: &str, percent: Option<f64>| {
        installs.set([("g".to_string(), install_job("j1", state, percent))].into_iter().collect());
    };
    set("downloading", Some(40.0));
    TimeoutFuture::new(0).await;
    assert_eq!(ring_percent(&c), "--p:40");

    set("downloading", Some(20.0));
    TimeoutFuture::new(0).await;
    assert_eq!(ring_percent(&c), "--p:40", "a lower percent can't take the ring back");
    let badge = c.query_selector(".install-badge").unwrap().unwrap();
    assert!(badge.text_content().unwrap().contains("20"), "the badge still says it as it is");

    set("downloading", Some(60.0));
    TimeoutFuture::new(0).await;
    assert_eq!(ring_percent(&c), "--p:60");

    set("queued", None);
    TimeoutFuture::new(0).await;
    assert_eq!(ring_percent(&c), "--p:0", "queued again starts over");
    set("downloading", Some(10.0));
    TimeoutFuture::new(0).await;
    assert_eq!(ring_percent(&c), "--p:10");

    installs.set([("g".to_string(), install_job("j2", "downloading", Some(5.0)))].into_iter().collect());
    TimeoutFuture::new(0).await;
    assert_eq!(ring_percent(&c), "--p:5", "a new job starts over");
    remove_container(&c);
}

#[wasm_bindgen_test]
async fn a_box_cover_is_tinted_once_from_its_own_art() {
    home_player_web::i18n::set_language("en");
    let url = js_sys::eval(
        "const c = document.createElement('canvas'); c.width = c.height = 8; \
         const x = c.getContext('2d'); x.fillStyle = 'rgb(200, 30, 30)'; x.fillRect(0, 0, 8, 8); c.toDataURL()",
    )
    .unwrap()
    .as_string()
    .unwrap();
    let item = Item { poster_url: Some(url), image_url: None, ..game(false) };
    let c = mount_container();
    leptos::mount_to(c.clone(), move || {
        leptos::view! {
            <LandscapeInsetCard item=item base="".to_string() focused=Signal::derive(|| false) on_click=leptos::Callback::new(|_| {}) on_hover=Callback::new(|_| {}) />
        }
    });
    let img = c.query_selector(".card-art.boxart").unwrap().unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    // Lazily loaded: it has to come on screen before it is fetched.
    img.scroll_into_view();
    gloo_timers::future::TimeoutFuture::new(300).await;
    let style = img.get_attribute("style").unwrap_or_default();
    assert!(style.contains("linear-gradient"), "got: {style}");
    assert!(style.contains("hsl("), "from the cover's palette, got: {style}");
    assert!(!style.contains("--a"), "not from the room's colours");
    remove_container(&c);
}

#[wasm_bindgen_test]
fn boxart_ground_does_not_follow_the_room() {
    home_player_web::i18n::set_language("en");
    const SCSS: &str = include_str!("../styles/app.scss");
    let rule = SCSS.split(".card .card-art.boxart {").nth(1).unwrap();
    let rule = rule.split('}').next().unwrap();
    assert!(!rule.contains("--a"), "a relight would repaint every cover: {rule}");
}

#[wasm_bindgen_test]
fn boxart_rule_contains_the_whole_cover() {
    home_player_web::i18n::set_language("en");
    const SCSS: &str = include_str!("../styles/app.scss");
    let rule = SCSS.split(".card .card-art.boxart {").nth(1).expect("a boxart rule must exist");
    let rule = rule.split('}').next().unwrap();
    assert!(rule.contains("object-fit: contain"), "got: {rule}");
}

#[wasm_bindgen_test]
fn install_labels_and_badges_speak_swedish() {
    home_player_web::i18n::set_language("sv");
    let item = game_with_install(
        r#"{"job_id":"j1","game_id":"g","state":"downloading","percent":42.5}"#,
    );
    assert_eq!(install_progress(&item).unwrap().0, "Installerar 42\u{a0}%");
    assert_eq!(
        request_badge_at(&upcoming_with(Some("searching"), r#","expected_at":"2026-08-11""#), TODAY).as_deref(),
        Some("Söker…")
    );
    let future = request_badge_at(&upcoming_with(None, r#""expected_at":"2027-03-11""#), TODAY).unwrap();
    assert!(future.contains("mars"), "{future}");
}

// ── subtitles the backend sends as English text plus the numbers behind it ──

fn with_meta(item_type: ItemType, id: &str, subtitle: &str, meta: serde_json::Value) -> Item {
    Item { id: id.into(), item_type, subtitle: Some(subtitle.into()), metadata: meta, ..item() }
}

#[wasm_bindgen_test]
fn the_requests_card_counts_in_the_current_language() {
    let card = with_meta(
        ItemType::Upcoming,
        "requests:overflow:upcoming-movies",
        "3 waiting for approval",
        serde_json::json!({"count": 3}),
    );
    home_player_web::i18n::set_language("sv");
    assert_eq!(subtitle_line(&card).as_deref(), Some("3 väntar på godkännande"));
    home_player_web::i18n::set_language("en");
    assert_eq!(subtitle_line(&card).as_deref(), Some("3 waiting for approval"));
    let bare = Item { metadata: serde_json::Value::Null, ..card };
    assert_eq!(subtitle_line(&bare).as_deref(), Some("3 waiting for approval"));
}

#[wasm_bindgen_test]
fn a_series_card_words_its_counts_in_the_current_language() {
    let season = with_meta(
        ItemType::Upcoming, "sonarr:series:1", "Season 2, 6 episodes",
        serde_json::json!({"season_number": 2, "season_count": 1, "episode_count": 6}),
    );
    let several = with_meta(
        ItemType::Upcoming, "sonarr:series:2", "3 seasons, 12 episodes",
        serde_json::json!({"season_count": 3, "episode_count": 12}),
    );
    let lone = with_meta(ItemType::Upcoming, "sonarr:series:3", "S22 E10 · The Final", serde_json::json!({"air_date": "2026-11-05"}));
    home_player_web::i18n::set_language("sv");
    assert_eq!(subtitle_line(&season).as_deref(), Some("Säsong 2, 6 avsnitt"));
    assert_eq!(subtitle_line(&several).as_deref(), Some("3 säsonger, 12 avsnitt"));
    assert_eq!(subtitle_line(&lone).as_deref(), Some("S22 E10 · The Final"));
    home_player_web::i18n::set_language("en");
    assert_eq!(subtitle_line(&season).as_deref(), Some("Season 2, 6 episodes"));
    assert_eq!(subtitle_line(&several).as_deref(), Some("3 seasons, 12 episodes"));
}

#[wasm_bindgen_test]
fn a_game_card_names_its_source_like_the_browse_chips() {
    let game = |source: &str| with_meta(ItemType::Game, "gamesync:g", "PC classic", serde_json::json!({"source": source}));
    home_player_web::i18n::set_language("en");
    assert_eq!(subtitle_line(&game("local")).as_deref(), Some("PC classics"));
    assert_eq!(subtitle_line(&game("retroarch")).as_deref(), Some("Retro"));
    assert_eq!(subtitle_line(&game("steam")).as_deref(), Some("Steam"));
    // A source with no label keeps what the backend wrote.
    assert_eq!(subtitle_line(&game("gog")).as_deref(), Some("PC classic"));
    home_player_web::i18n::set_language("sv");
    assert_eq!(subtitle_line(&game("local")).as_deref(), Some("PC-klassiker"));
}


// ── download progress ───────────────────────────────────────────────────────

fn dl(state: &str, percent: Option<f64>) -> Download {
    Download { state: state.into(), percent, seconds_left: None, reason: None }
}

#[wasm_bindgen_test]
fn a_download_shows_how_far_it_has_got() {
    home_player_web::i18n::set_language("en");
    assert_eq!(download_badge(&dl("downloading", Some(42.7))).as_deref(), Some("Downloading 42%"));
}

#[wasm_bindgen_test]
fn a_download_with_no_size_yet_just_says_downloading() {
    home_player_web::i18n::set_language("en");
    assert_eq!(download_badge(&dl("downloading", None)).as_deref(), Some("Downloading"));
}

#[wasm_bindgen_test]
fn a_blocked_import_asks_for_attention() {
    home_player_web::i18n::set_language("en");
    assert_eq!(download_badge(&dl("blocked", Some(100.0))).as_deref(), Some("Needs attention"));
}

#[wasm_bindgen_test]
fn waiting_states_have_words_not_numbers() {
    home_player_web::i18n::set_language("sv");
    assert_eq!(download_badge(&dl("queued", Some(0.0))).as_deref(), Some("I kö"));
    assert_eq!(download_badge(&dl("importing", Some(100.0))).as_deref(), Some("Importerar…"));
    assert_eq!(download_badge(&dl("stalled", Some(3.0))).as_deref(), Some("Står still"));
}

#[wasm_bindgen_test]
fn a_download_rides_the_same_ring_as_an_install() {
    assert_eq!(download_phase(&dl("blocked", None)), Some(RingPhase::Blocked));
    assert_eq!(download_phase(&dl("downloading", Some(25.0))), Some(RingPhase::Filling(0.25)));
    assert_eq!(download_phase(&dl("downloading", None)), Some(RingPhase::Spinning));
    assert_eq!(download_phase(&dl("importing", Some(100.0))), Some(RingPhase::Verifying));
    assert_eq!(download_phase(&dl("queued", None)), Some(RingPhase::Queued));
}

#[wasm_bindgen_test]
fn rows_progress_is_used_until_the_ws_speaks() {
    let item = upcoming_with(Some("downloading"),
        r#","tmdb_id":7,"download":{"state":"downloading","percent":10.0}"#);
    assert_eq!(current_download(&item, None).and_then(|d| d.percent), Some(10.0));
}

#[wasm_bindgen_test]
fn the_ws_snapshot_wins_and_absence_means_done() {
    let _ = create_runtime();
    let item = upcoming_with(Some("downloading"),
        r#","tmdb_id":7,"download":{"state":"downloading","percent":10.0}"#);
    let live = create_rw_signal(Some(HashMap::from([("tmdb:7".to_string(), dl("downloading", Some(90.0)))])));
    assert_eq!(current_download(&item, Some(live)).and_then(|d| d.percent), Some(90.0));
    live.set(Some(HashMap::new()));
    assert_eq!(current_download(&item, Some(live)), None);
}

#[wasm_bindgen_test]
fn a_series_is_matched_by_tvdb_before_tmdb() {
    let item = upcoming_with(None, r#","tvdb_id":5,"tmdb_id":9"#);
    assert_eq!(item.identity().as_deref(), Some("tvdb:5"));
}

#[wasm_bindgen_test]
fn an_incoming_card_draws_the_ring_with_its_trail() {
    home_player_web::i18n::set_language("en");
    let item = upcoming_with(Some("downloading"),
        r#","tmdb_id":7,"download":{"state":"downloading","percent":40.0}"#);
    let container = mount_card(CardStyle::Poster, item, "");
    let ring = container.query_selector(".install-ring.filling").unwrap()
        .expect("an incoming title being fetched must show the ring");
    assert!(ring.get_attribute("style").unwrap().contains("--p:40"));
    assert!(container.query_selector(".install-trail").unwrap().is_some(),
        "the rest of the lap must glow so a low percent still looks alive");
    assert!(container.query_selector(".progress").unwrap().is_none(),
        "a download must not look like watch progress");
    let badge = container.query_selector(".badge").unwrap().unwrap().text_content().unwrap();
    assert_eq!(badge, "Downloading 40%");
    remove_container(&container);
}

#[wasm_bindgen_test]
fn a_blocked_import_is_a_full_amber_ring_without_a_trail() {
    let item = upcoming_with(Some("downloading"),
        r#","tmdb_id":7,"download":{"state":"blocked","percent":100.0}"#);
    let container = mount_card(CardStyle::Poster, item, "");
    assert!(container.query_selector(".install-ring.blocked").unwrap().is_some());
    assert!(container.query_selector(".install-trail").unwrap().is_none());
    remove_container(&container);
}
