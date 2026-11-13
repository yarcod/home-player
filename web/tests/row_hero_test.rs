use home_player_web::components::hero::{HeroBanner, Wall};
use home_player_web::components::row::ContentRow;
use home_player_web::nav::Focus;
use leptos::{Signal, SignalSet};
use home_player_web::model::{Action, ActionType, CardStyle, Item, ItemType, Row};
use leptos::Callback;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

// ─── helpers ────────────────────────────────────────────────────────────────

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

fn make_item(id: &str, title: &str) -> Item {
    Item {
        id: id.into(),
        title: title.into(),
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

fn make_row(n_items: usize) -> Row {
    let items = (0..n_items)
        .map(|i| make_item(&format!("item-{i}"), &format!("Item {i}")))
        .collect();
    Row {
        id: "row-1".into(),
        title: "Test Row".into(),
        title_key: None,
        card_style: CardStyle::Landscape,
        priority: 10,
        items,
    }
}

// ─── ContentRow DOM tests ────────────────────────────────────────────────────

/// ContentRow renders the row title as an h2 element.
#[wasm_bindgen_test]
fn dom_content_row_renders_title() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let row = make_row(2);
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <ContentRow row base="http://base".to_string() row_index=0 focus=leptos::create_rw_signal(Focus { row: 0, col: 0, on_hero: true }) on_select=leptos::Callback::new(|_| {}) on_hover=leptos::Callback::new(|_| {}) />
        }
    });

    let h2 = container
        .query_selector("h2.row-title")
        .unwrap()
        .expect("h2.row-title must be present");

    assert_eq!(h2.text_content().unwrap_or_default(), "Test Row");

    remove_container(&container);
}

/// ContentRow renders N cards for N items.
#[wasm_bindgen_test]
fn dom_content_row_renders_correct_card_count() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let row = make_row(3);
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <ContentRow row base="http://base".to_string() row_index=0 focus=leptos::create_rw_signal(Focus { row: 0, col: 0, on_hero: true }) on_select=leptos::Callback::new(|_| {}) on_hover=leptos::Callback::new(|_| {}) />
        }
    });

    let row_track = container
        .query_selector(".row-track")
        .unwrap()
        .expect(".row-track must be present");

    // Each card renders a [data-testid^="card-"] div (landscape, landscape-inset, or poster)
    let cards = row_track
        .query_selector_all("[data-testid^='card-']")
        .unwrap();
    assert_eq!(cards.length(), 3, "expected 3 cards for a row with 3 items");

    remove_container(&container);
}

/// When active=true, the row title has the "active" class.
#[wasm_bindgen_test]
fn dom_content_row_active_title_class() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let row = make_row(1);
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <ContentRow row base="http://base".to_string() row_index=0 focus=leptos::create_rw_signal(Focus { row: 0, col: 0, on_hero: false }) on_select=leptos::Callback::new(|_| {}) on_hover=leptos::Callback::new(|_| {}) />
        }
    });

    let h2 = container
        .query_selector("h2.row-title")
        .unwrap()
        .expect("h2.row-title must be present");

    let cls = h2.get_attribute("class").unwrap_or_default();
    assert!(
        cls.split_whitespace().any(|c| c == "active"),
        "expected 'active' in class list when active=true, got: {cls:?}"
    );

    remove_container(&container);
}

/// When active=false, the row title does NOT have the "active" class.
#[wasm_bindgen_test]
fn dom_content_row_inactive_title_class() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let row = make_row(1);
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <ContentRow row base="http://base".to_string() row_index=0 focus=leptos::create_rw_signal(Focus { row: 0, col: 0, on_hero: true }) on_select=leptos::Callback::new(|_| {}) on_hover=leptos::Callback::new(|_| {}) />
        }
    });

    let h2 = container
        .query_selector("h2.row-title")
        .unwrap()
        .expect("h2.row-title must be present");

    let cls = h2.get_attribute("class").unwrap_or_default();
    assert!(
        !cls.split_whitespace().any(|c| c == "active"),
        "expected 'active' to be absent when active=false, got: {cls:?}"
    );

    remove_container(&container);
}

/// When active=true and focused_col=1, the second card has the "focused" class.
#[wasm_bindgen_test]
fn dom_content_row_focused_card_highlighted() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let row = make_row(3);
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <ContentRow row base="http://base".to_string() row_index=0 focus=leptos::create_rw_signal(Focus { row: 0, col: 1, on_hero: false }) on_select=leptos::Callback::new(|_| {}) on_hover=leptos::Callback::new(|_| {}) />
        }
    });

    let cards = container
        .query_selector_all("[data-testid='card-landscape']")
        .unwrap();

    assert_eq!(cards.length(), 3);

    // card at index 1 should have "focused"
    let card1 = cards.get(1).unwrap().dyn_into::<web_sys::Element>().unwrap();
    let cls = card1.get_attribute("class").unwrap_or_default();
    assert!(
        cls.split_whitespace().any(|c| c == "focused"),
        "expected card[1] to have 'focused' class, got: {cls:?}"
    );

    // card at index 0 should NOT have "focused"
    let card0 = cards.get(0).unwrap().dyn_into::<web_sys::Element>().unwrap();
    let cls0 = card0.get_attribute("class").unwrap_or_default();
    assert!(
        !cls0.split_whitespace().any(|c| c == "focused"),
        "expected card[0] to NOT have 'focused' class, got: {cls0:?}"
    );

    remove_container(&container);
}

/// When active=false, no card has the "focused" class even if focused_col=0.
#[wasm_bindgen_test]
fn dom_content_row_inactive_no_focused_card() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let row = make_row(2);
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <ContentRow row base="http://base".to_string() row_index=0 focus=leptos::create_rw_signal(Focus { row: 0, col: 0, on_hero: true }) on_select=leptos::Callback::new(|_| {}) on_hover=leptos::Callback::new(|_| {}) />
        }
    });

    let cards = container
        .query_selector_all("[data-testid='card-landscape']")
        .unwrap();

    for i in 0..cards.length() {
        let card = cards.get(i).unwrap().dyn_into::<web_sys::Element>().unwrap();
        let cls = card.get_attribute("class").unwrap_or_default();
        assert!(
            !cls.split_whitespace().any(|c| c == "focused"),
            "expected no 'focused' class on card[{i}] when active=false, got: {cls:?}"
        );
    }

    remove_container(&container);
}

// ─── HeroBanner DOM tests ────────────────────────────────────────────────────

fn hero_item() -> Item {
    make_item("hero-1", "The Movie")
}

fn hero_item_with_subtitle() -> Item {
    Item {
        subtitle: Some("Season 2 • Episode 3".into()),
        ..hero_item()
    }
}

fn hero_item_with_logo() -> Item {
    Item {
        logo_url: Some("/proxy/j/Logo".into()),
        ..hero_item()
    }
}

fn hero_item_with_progress(p: f64) -> Item {
    Item {
        progress: Some(p),
        ..hero_item()
    }
}

fn hero_item_with_details_action() -> Item {
    Item {
        action: Action { action_type: ActionType::Details, value: "x".into() },
        ..hero_item()
    }
}

/// HeroBanner renders a [data-testid="hero"] header element.
#[wasm_bindgen_test]
fn dom_hero_banner_renders_root() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let hero = container
        .query_selector("[data-testid='hero']")
        .unwrap()
        .expect("[data-testid='hero'] must be present");

    let tag = hero.tag_name().to_lowercase();
    assert_eq!(tag, "header", "hero root must be a <header>");

    remove_container(&container);
}

/// Without logo_url, HeroBanner renders the item title as an h1.
#[wasm_bindgen_test]
fn dom_hero_banner_title_fallback() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let h1 = container
        .query_selector("h1.hero-title")
        .unwrap()
        .expect("h1.hero-title must be present when no logo_url");

    assert_eq!(h1.text_content().unwrap_or_default(), "The Movie");

    remove_container(&container);
}

/// With logo_url, HeroBanner renders an img.hero-logo (no h1.hero-title).
#[wasm_bindgen_test]
fn dom_hero_banner_logo_image() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item_with_logo() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let logo = container
        .query_selector("img.hero-logo")
        .unwrap()
        .expect("img.hero-logo must be present when logo_url is set");

    let src = logo.get_attribute("src").expect("img.hero-logo must have src");
    assert_eq!(src, "http://base/proxy/j/Logo");

    // No title h1 should be rendered
    let h1 = container.query_selector("h1.hero-title").unwrap();
    assert!(h1.is_none(), "h1.hero-title must not be present when logo_url is set");

    remove_container(&container);
}

/// HeroBanner renders the Play button by default (no progress).
#[wasm_bindgen_test]
fn dom_hero_banner_play_button() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let btn = container
        .query_selector("[data-testid='hero-play']")
        .unwrap()
        .expect("[data-testid='hero-play'] must be present");

    assert_eq!(btn.text_content().unwrap_or_default(), "Play");

    remove_container(&container);
}

/// HeroBanner renders "Resume" when progress > 0.
#[wasm_bindgen_test]
fn dom_hero_banner_resume_button_when_progress() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item_with_progress(0.4) base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let btn = container
        .query_selector("[data-testid='hero-play']")
        .unwrap()
        .expect("[data-testid='hero-play'] must be present");

    assert_eq!(btn.text_content().unwrap_or_default(), "Resume");

    remove_container(&container);
}

/// HeroBanner renders the Details button.
#[wasm_bindgen_test]
fn dom_hero_banner_details_button() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let btn = container
        .query_selector("[data-testid='hero-details']")
        .unwrap()
        .expect("[data-testid='hero-details'] must be present");

    assert_eq!(btn.text_content().unwrap_or_default().trim(), "More info");

    remove_container(&container);
}

/// HeroBanner renders the progress bar when progress is Some(p) with p > 0.0.
#[wasm_bindgen_test]
fn dom_hero_banner_progress_bar() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item_with_progress(0.75) base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let fill = container
        .query_selector(".hero-progress-fill")
        .unwrap()
        .expect(".hero-progress-fill must be present when progress is Some with p > 0.0");

    let style = fill.get_attribute("style").expect(".hero-progress-fill must have a style attribute");
    assert_eq!(style, "width:75%");

    remove_container(&container);
}

/// HeroBanner does NOT render the progress bar when progress is Some(0.0).
#[wasm_bindgen_test]
fn dom_hero_banner_no_progress_bar_at_zero() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item_with_progress(0.0) base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let fill = container
        .query_selector(".hero-progress-fill")
        .unwrap();
    assert!(
        fill.is_none(),
        "expected no .hero-progress-fill when progress is Some(0.0)"
    );

    remove_container(&container);
}

/// HeroBanner has "focused" class when focused=Signal::derive(|| true).
#[wasm_bindgen_test]
fn dom_hero_banner_focused_class() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item() base="http://base".to_string() focused=Signal::derive(|| true)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let hero = container
        .query_selector("[data-testid='hero']")
        .unwrap()
        .expect("[data-testid='hero'] must be present");

    let cls = hero.get_attribute("class").unwrap_or_default();
    assert!(
        cls.split_whitespace().any(|c| c == "focused"),
        "expected 'focused' in class when focused=Signal::derive(|| true), got: {cls:?}"
    );

    remove_container(&container);
}

/// HeroBanner renders subtitle when present.
#[wasm_bindgen_test]
fn dom_hero_banner_subtitle_rendered() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item_with_subtitle() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let subtitle = container
        .query_selector("p.hero-subtitle")
        .unwrap()
        .expect("p.hero-subtitle must be present when subtitle is set");

    assert_eq!(subtitle.text_content().unwrap_or_default(), "Season 2 • Episode 3");

    remove_container(&container);
}

/// The art hangs on the wall behind the page, so that it outlives each slide's words.
#[wasm_bindgen_test]
async fn dom_wall_shows_the_art_it_is_given() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! { <Wall art=Signal::derive(|| Some("http://base/proxy/j/Backdrop".to_string())) /> }
    });

    gloo_timers::future::TimeoutFuture::new(0).await;
    let img = container.query_selector(".wall img").unwrap().expect("the wall must show the art");
    assert_eq!(img.get_attribute("src").unwrap(), "http://base/proxy/j/Backdrop");

    remove_container(&container);
}

/// The drift holds while the wall is out of sight, so a covered or unwatched page
/// draws no frames for it.
#[wasm_bindgen_test]
async fn dom_wall_holds_its_drift_when_held() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let held = leptos::create_rw_signal(false);
    leptos::mount_to(container.clone(), move || {
        leptos::view! { <Wall art=Signal::derive(|| Some("http://base/proxy/j/Backdrop".to_string()))
                              held=Signal::from(held) /> }
    });
    gloo_timers::future::TimeoutFuture::new(0).await;
    let wall = container.query_selector(".wall").unwrap().unwrap();
    assert!(!wall.class_list().contains("held"));
    held.set(true);
    assert!(wall.class_list().contains("held"), "a held wall must say so");
    held.set(false);
    assert!(!wall.class_list().contains("held"));
    remove_container(&container);
}

/// The same art again is not a new picture: no new <img> to fetch, decode and drift.
#[wasm_bindgen_test]
async fn dom_wall_keeps_its_img_for_the_same_art() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    // Art that loads: an unreachable URL's error would clear the wall at some point.
    let art = leptos::create_rw_signal(Some(PIXEL.to_string()));
    leptos::mount_to(container.clone(), move || {
        leptos::view! { <Wall art=Signal::from(art) /> }
    });
    gloo_timers::future::TimeoutFuture::new(0).await;
    let before = container.query_selector(".wall img").unwrap().unwrap();
    art.set(Some(PIXEL.to_string()));
    gloo_timers::future::TimeoutFuture::new(0).await;
    let imgs = container.query_selector_all(".wall img").unwrap();
    assert_eq!(imgs.length(), 1);
    let after = container.query_selector(".wall img").unwrap().unwrap();
    assert!(before.is_same_node(Some(&after)), "the same art must keep its <img>");
    remove_container(&container);
}

/// With nothing to show, the wall is bare rather than holding the last slide's art.
#[wasm_bindgen_test]
fn dom_wall_is_bare_without_art() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! { <Wall art=Signal::derive(|| None::<String>) /> }
    });
    assert!(container.query_selector(".wall img").unwrap().is_none());
    remove_container(&container);
}

/// A cover that flew in with a whole hero: with reduced motion, it just appears.
#[wasm_bindgen_test]
fn the_box_cover_does_not_slide_in_under_reduced_motion() {
    home_player_web::i18n::set_language("en");
    const SCSS: &str = include_str!("../styles/app.scss");
    let block = SCSS.split("prefers-reduced-motion").nth(1).expect("a reduced-motion block");
    assert!(block.contains(".hero-boxart"), "it must be in the animation: none list");
}

const PIXEL: &str = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

/// A box-art slide leaves the wall bare, but by fading away, as any other art does.
#[wasm_bindgen_test]
async fn dom_wall_fades_away_when_its_art_goes() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let art = leptos::create_rw_signal(Some(PIXEL.to_string()));
    leptos::mount_to(container.clone(), move || {
        leptos::view! { <Wall art=Signal::from(art) /> }
    });
    gloo_timers::future::TimeoutFuture::new(100).await;
    let img = container.query_selector(".wall img").unwrap().expect("art on the wall");
    assert!(img.class_list().contains("in"), "it has loaded and shown");

    art.set(None);
    gloo_timers::future::TimeoutFuture::new(0).await;
    let still = container.query_selector(".wall img").unwrap().expect("still there, fading");
    assert!(still.is_same_node(Some(&img)));
    assert!(!img.class_list().contains("in"), "dropping `in` is what runs the fade");

    gloo_timers::future::TimeoutFuture::new(1000).await;
    assert!(container.query_selector(".wall img").unwrap().is_some(), "not gone mid-fade");
    gloo_timers::future::TimeoutFuture::new(800).await;
    assert!(container.query_selector(".wall img").unwrap().is_none(), "gone once faded");
    remove_container(&container);
}

/// The same art coming back while it fades takes the wall again.
#[wasm_bindgen_test]
async fn dom_wall_shows_art_that_returns_while_it_fades() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let art = leptos::create_rw_signal(Some(PIXEL.to_string()));
    leptos::mount_to(container.clone(), move || {
        leptos::view! { <Wall art=Signal::from(art) /> }
    });
    gloo_timers::future::TimeoutFuture::new(100).await;
    art.set(None);
    gloo_timers::future::TimeoutFuture::new(50).await;
    art.set(Some(PIXEL.to_string()));
    gloo_timers::future::TimeoutFuture::new(100).await;
    assert_eq!(container.query_selector_all(".wall img.in").unwrap().length(), 1, "lit again");
    gloo_timers::future::TimeoutFuture::new(1700).await;
    assert_eq!(container.query_selector_all(".wall img").unwrap().length(), 1, "the faded one went");
    assert_eq!(container.query_selector_all(".wall img.in").unwrap().length(), 1, "the new one stays");
    remove_container(&container);
}

/// Art that can't load leaves nothing behind, not the last slide's art under new words.
#[wasm_bindgen_test]
async fn dom_wall_goes_bare_when_art_fails() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! { <Wall art=Signal::derive(|| Some("http://127.0.0.1:1/gone.jpg".to_string())) /> }
    });
    gloo_timers::future::TimeoutFuture::new(300).await;
    assert!(container.query_selector(".wall img").unwrap().is_none());
    remove_container(&container);
}

/// One slide has no timer: there is nothing to turn to.
#[wasm_bindgen_test]
fn dom_hero_banner_one_slide_has_no_segments() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });
    assert!(container.query_selector("[data-testid=hero-segments]").unwrap().is_none());
    remove_container(&container);
}

/// One segment per slide, the earlier ones full and only the current one timing.
#[wasm_bindgen_test]
fn dom_hero_banner_marks_the_current_segment() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                slide_count=3 slide_index=1
                on_hover=Callback::new(|_: usize| {}) />
        }
    });
    assert_eq!(container.query_selector_all(".hero-segment").unwrap().length(), 3);
    assert_eq!(container.query_selector_all(".hero-segment.done").unwrap().length(), 1);
    assert_eq!(container.query_selector_all(".hero-segment.current").unwrap().length(), 1);
    remove_container(&container);
}

/// Clicking [data-testid="hero-play"] fires the on_play callback.
#[wasm_bindgen_test]
fn dom_hero_banner_play_button_fires_callback() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let fired = Rc::new(Cell::new(false));
    let fired_clone = fired.clone();
    leptos::mount_to(container.clone(), move || {
        let fired_inner = fired_clone.clone();
        leptos::view! {
            <HeroBanner item=hero_item() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(move |_| fired_inner.set(true))
                on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let btn = container
        .query_selector("[data-testid='hero-play']")
        .unwrap()
        .expect("[data-testid='hero-play'] must be present")
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();

    btn.click();

    assert!(fired.get(), "on_play callback must fire when hero-play button is clicked");

    remove_container(&container);
}

/// HeroBanner hides the Play button for details-only items (e.g. a game
/// heroed in a browser has nothing to "play" until launched from the overlay).
#[wasm_bindgen_test]
fn dom_hero_banner_hides_play_for_details_only_item() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=hero_item_with_details_action() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });

    let play = container.query_selector("[data-testid='hero-play']").unwrap();
    assert!(play.is_none(), "hero-play must be absent for a details-only item");

    let details = container
        .query_selector("[data-testid='hero-details']")
        .unwrap();
    assert!(details.is_some(), "hero-details must still be present for a details-only item");

    remove_container(&container);
}


/// A game with only a cover shows it as a portrait beside its title.
#[wasm_bindgen_test]
fn dom_hero_banner_box_art_only_shows_the_cover() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let game = Item {
        item_type: ItemType::Game,
        title: "Tetris".into(),
        metadata: serde_json::Value::Null,
        ..hero_item()
    };
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=game.clone() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });
    let img = container.query_selector("img.hero-boxart").unwrap().expect("box art");
    assert_eq!(img.get_attribute("src").unwrap(), "http://base/proxy/j/Primary");
    let h1 = container.query_selector("h1.hero-title").unwrap().expect("title");
    assert_eq!(h1.text_content().unwrap_or_default(), "Tetris");
    remove_container(&container);
}

fn hero_with_genres() -> Item {
    Item {
        metadata: serde_json::json!({"genres": ["Animation"]}),
        ..hero_item()
    }
}

fn mount_hero(item: Item) -> web_sys::HtmlElement {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <HeroBanner item=item.clone() base="http://base".to_string() focused=Signal::derive(|| false)
                on_play=Callback::new(|_| {}) on_details=Callback::new(|_| {})
                focused_button=Signal::derive(|| 0usize)
                on_hover=Callback::new(|_: usize| {}) />
        }
    });
    container
}

fn text_of(container: &web_sys::HtmlElement, selector: &str) -> String {
    container.query_selector(selector).unwrap().expect(selector).text_content().unwrap_or_default()
}

#[wasm_bindgen_test]
fn hero_buttons_speak_swedish() {
    home_player_web::i18n::set_language("sv");
    let container = mount_hero(hero_item());
    assert_eq!(text_of(&container, "[data-testid='hero-play']"), "Spela upp");
    assert_eq!(text_of(&container, "[data-testid='hero-details']"), "Mer info");
    remove_container(&container);
}

#[wasm_bindgen_test]
fn hero_facts_follow_a_live_language_change() {
    home_player_web::i18n::set_language("en");
    home_player_web::i18n::init("http://127.0.0.1:1");
    home_player_web::i18n::set_language("sv");
    let container = mount_hero(hero_with_genres());
    assert_eq!(text_of(&container, ".hero-facts"), "Animerat");
    home_player_web::i18n::set_language("en");
    assert_eq!(text_of(&container, ".hero-facts"), "Animation");
    assert_eq!(text_of(&container, "[data-testid='hero-play']"), "Play");
    remove_container(&container);
}

#[wasm_bindgen_test]
fn hero_resume_says_fortsatt_and_a_game_says_spela() {
    home_player_web::i18n::set_language("sv");
    let container = mount_hero(hero_item_with_progress(0.4));
    assert_eq!(text_of(&container, "[data-testid='hero-play']"), "Fortsätt");
    remove_container(&container);
    let game = Item { item_type: ItemType::Game, ..hero_item() };
    let container = mount_hero(game);
    assert_eq!(text_of(&container, "[data-testid='hero-play']"), "Spela");
    remove_container(&container);
    home_player_web::i18n::set_language("en");
}
