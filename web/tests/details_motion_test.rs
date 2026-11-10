//! The details page's opening and closing, frame by frame: nothing the viewer
//! is looking at may be taken away before what replaces it is on screen.

use gloo_timers::future::TimeoutFuture;
use home_player_web::components::details_page::{fade_for_launch, request_close, DetailsPage, Opening};
use home_player_web::hide_card_under_poster;
use home_player_web::model::{Action, ActionType, Item, ItemType};
use home_player_web::motion::Rect;
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn film() -> Item {
    Item {
        id: "jellyfin:movie:m".into(),
        title: "Eragon".into(),
        subtitle: None,
        item_type: ItemType::Movie,
        image_url: Some("/proxy/jellyfin/backdrop.jpg".into()),
        poster_url: Some("/proxy/jellyfin/poster.jpg".into()),
        logo_url: None,
        progress: None,
        metadata: serde_json::json!({"year": 2006}),
        action: Action { action_type: ActionType::Url, value: "/play/m".into() },
    }
}

fn document() -> web_sys::Document {
    web_sys::window().unwrap().document().unwrap()
}

async fn next_frame() {
    let frame = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window().unwrap().request_animation_frame(&resolve).unwrap();
    });
    JsFuture::from(frame).await.unwrap();
}

fn opacity(el: &web_sys::Element) -> f64 {
    web_sys::window()
        .unwrap()
        .get_computed_style(el)
        .unwrap()
        .unwrap()
        .get_property_value("opacity")
        .unwrap()
        .parse()
        .unwrap()
}

fn query(selector: &str) -> Option<web_sys::HtmlElement> {
    document().query_selector(selector).unwrap().and_then(|e| e.dyn_into().ok())
}

/// A home screen with one layer, gone again when dropped.
struct Home {
    root: web_sys::HtmlElement,
    layer: web_sys::HtmlElement,
}

impl Home {
    fn new() -> Self {
        let root: web_sys::HtmlElement = document().create_element("div").unwrap().dyn_into().unwrap();
        root.set_id("home-player-root");
        let layer: web_sys::HtmlElement = document().create_element("div").unwrap().dyn_into().unwrap();
        layer.set_class_name("wall");
        root.append_child(&layer).unwrap();
        document().body().unwrap().append_child(&root).unwrap();
        Home { root, layer }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        self.root.remove();
    }
}

/// Where a mounted page lives, gone again when dropped.
struct Mounted(web_sys::HtmlElement);

impl Drop for Mounted {
    fn drop(&mut self) {
        self.0.remove();
    }
}

fn mount_page() -> Mounted {
    let container: web_sys::HtmlElement = document().create_element("div").unwrap().dyn_into().unwrap();
    document().body().unwrap().append_child(&container).unwrap();
    leptos::mount_to(container.clone(), || {
        view! {
            <DetailsPage item=film() base="http://127.0.0.1:1".to_string() from=None
                on_play=Callback::new(|_| {}) on_close=Callback::new(|_| {}) />
        }
    });
    Mounted(container)
}

#[wasm_bindgen_test]
async fn home_stays_up_until_the_ground_covers_it() {
    let home = Home::new();
    let _page = mount_page();
    let started = js_sys::Date::now();
    let mut covered = false;
    while js_sys::Date::now() - started < 1200.0 {
        next_frame().await;
        let Some(ground) = query(".details-ground") else { continue };
        let ground = opacity(&ground);
        covered |= ground >= 0.999;
        if ground < 0.999 {
            assert_eq!(opacity(&home.layer), 1.0, "home went away with the ground at {ground}");
        }
    }
    assert!(covered, "the ground arrived");
    assert!(opacity(&home.layer) < 0.01, "and then home went");
}

#[wasm_bindgen_test]
async fn play_before_the_ground_arrives_still_takes_home_away() {
    let home = Home::new();
    let _page = mount_page();
    TimeoutFuture::new(100).await;
    fade_for_launch(50);
    TimeoutFuture::new(200).await;
    assert!(opacity(&home.layer) < 0.01, "home is at {}", opacity(&home.layer));
}

const CARD: Rect = Rect { left: 100.0, top: 100.0, width: 200.0, height: 300.0 };

/// A home screen with a card on it, and a page opened from that card.
struct OpenedFromCard {
    _home: Home,
    _page: Mounted,
    details: RwSignal<Option<Opening>>,
    card: web_sys::HtmlElement,
}

fn open_from_card() -> OpenedFromCard {
    let home = Home::new();
    let rows: web_sys::HtmlElement = document().create_element("div").unwrap().dyn_into().unwrap();
    rows.set_class_name("rows");
    home.root.append_child(&rows).unwrap();
    let card: web_sys::HtmlElement = document().create_element("div").unwrap().dyn_into().unwrap();
    card.set_attribute("data-item", &film().id).unwrap();
    card.set_attribute("style", "position:fixed;left:100px;top:100px;width:200px;height:300px").unwrap();
    rows.append_child(&card).unwrap();

    let details = create_rw_signal(None::<Opening>);
    hide_card_under_poster(details);
    let container: web_sys::HtmlElement = document().create_element("div").unwrap().dyn_into().unwrap();
    document().body().unwrap().append_child(&container).unwrap();
    leptos::mount_to(container.clone(), move || {
        view! {
            {move || details.get().map(|o| view! {
                <DetailsPage item=o.item base="http://127.0.0.1:1".to_string() from=o.from
                    on_play=Callback::new(|_| {}) on_close=Callback::new(move |_| details.set(None)) />
            })}
        }
    });
    details.set(Some(Opening { item: film(), from: Some(CARD), picture: None }));
    OpenedFromCard { _home: home, _page: Mounted(container), details, card }
}

fn inline(el: &web_sys::HtmlElement, prop: &str) -> String {
    el.style().get_property_value(prop).unwrap()
}

#[wasm_bindgen_test]
async fn a_card_under_its_poster_stays_painted() {
    let opened = open_from_card();
    TimeoutFuture::new(20).await;
    assert_eq!(inline(&opened.card, "visibility"), "");
    assert_eq!(inline(&opened.card, "opacity"), "0");
    opened.details.set(None);
}

#[wasm_bindgen_test]
async fn with_fades_only_nothing_flies_so_the_card_stays() {
    js_sys::eval("window.__HOMEPLAYER_MOTION__ = 'fades'").unwrap();
    let opened = open_from_card();
    TimeoutFuture::new(20).await;
    let shown = (inline(&opened.card, "visibility"), inline(&opened.card, "opacity"));
    js_sys::eval("delete window.__HOMEPLAYER_MOTION__").unwrap();
    opened.details.set(None);
    assert_eq!(shown, (String::new(), String::new()));
}

#[wasm_bindgen_test]
async fn the_card_is_back_a_frame_before_the_page_goes() {
    let opened = open_from_card();
    TimeoutFuture::new(100).await;
    assert_eq!(inline(&opened.card, "opacity"), "0", "hidden under the poster to begin with");
    assert!(request_close(Some(CARD), Some(opened.card.clone())));
    let mut frame = 0u32;
    let mut card_back = None;
    let mut page_gone = None;
    let started = js_sys::Date::now();
    while page_gone.is_none() && js_sys::Date::now() - started < 1500.0 {
        next_frame().await;
        frame += 1;
        if card_back.is_none() && inline(&opened.card, "opacity").is_empty() {
            card_back = Some(frame);
        }
        if query(".details-page").is_none() {
            page_gone = Some(frame);
        }
    }
    let (back, gone) = (card_back.expect("the card came back"), page_gone.expect("the page went"));
    assert!(gone > back, "card back at frame {back}, page gone at frame {gone}");
}

fn animation_count(el: &web_sys::Element) -> u32 {
    let get = js_sys::Reflect::get(el, &wasm_bindgen::JsValue::from_str("getAnimations")).unwrap();
    let list = get.unchecked_into::<js_sys::Function>().call0(el).unwrap();
    js_sys::Array::from(&list).length()
}

#[wasm_bindgen_test]
async fn a_normal_close_gives_home_back_its_own_opacity_and_lets_go() {
    let opened = open_from_card();
    let layer = opened._home.layer.clone();
    // A wall dimmed by scrolling: its own style says less than 1.
    layer.style().set_property("opacity", "0.5").unwrap();
    TimeoutFuture::new(900).await;
    assert!(opacity(&layer) < 0.01, "home had gone");
    assert!(request_close(Some(CARD), Some(opened.card.clone())));
    let started = js_sys::Date::now();
    let mut highest: f64 = 0.0;
    while query(".details-page").is_some() && js_sys::Date::now() - started < 1500.0 {
        next_frame().await;
        highest = highest.max(opacity(&layer));
    }
    assert!(query(".details-page").is_none(), "the page went");
    assert!(highest <= 0.5, "home went past its own opacity, to {highest}");
    assert_eq!(opacity(&layer), 0.5, "and arrived there");
    // The held fade lets go a painted frame after the page has gone.
    next_frame().await;
    next_frame().await;
    TimeoutFuture::new(20).await;
    assert_eq!(animation_count(&layer), 0, "nothing still holds home");
    assert_eq!(opacity(&layer), 0.5);
    layer.style().set_property("opacity", "0.2").unwrap();
    assert_eq!(opacity(&layer), 0.2, "and scrolling dims it again");
    layer.style().remove_property("opacity").unwrap();

    // And the next page's fade starts cleanly.
    opened.details.set(Some(Opening { item: film(), from: Some(CARD), picture: None }));
    TimeoutFuture::new(900).await;
    assert!(opacity(&layer) < 0.01, "home is at {}", opacity(&layer));
    assert_eq!(animation_count(&layer), 1, "the old fade doesn't linger");
    opened.details.set(None);
}

fn root_a1() -> String {
    document()
        .document_element()
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap()
        .style()
        .get_property_value("--a1")
        .unwrap()
}

/// A press within the settle: the room is relit as the page opens, before its
/// ground shows, not under it a moment later.
#[wasm_bindgen_test]
async fn a_page_opening_relights_at_once_and_cancels_the_settle() {
    use home_player_web::art;
    let _home = Home::new();
    let want = art::palette_from_name("Settling").base;
    art::light_when_settled(None, "Settling".into(), art::RELIGHT_SETTLE_MS);
    assert_ne!(root_a1(), want, "still settling");

    let _page = mount_page();
    TimeoutFuture::new(0).await;
    let ground = query(".details-ground").expect("the page is up");
    assert_eq!(opacity(&ground), 0.0, "the ground hasn't started");
    assert_eq!(root_a1(), want, "the room is already relit");

    // Nothing comes along when the old timer would have fired.
    let root = document().document_element().unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    root.style().set_property("--a1", "rgb(9, 9, 9)").unwrap();
    TimeoutFuture::new(art::RELIGHT_SETTLE_MS + 100).await;
    assert_eq!(root_a1(), "rgb(9, 9, 9)", "the settle's timer was cancelled");
}

/// The room's colours are worked out before the ground fades in, or a relight
/// for cold art would land under the open page.
#[wasm_bindgen_test]
async fn the_ground_waits_for_a_relight_still_in_flight() {
    use home_player_web::art;
    js_sys::eval("window.__realImage = window.Image; window.Image = function () { const i = document.createElement('img'); Object.defineProperty(i, 'src', { set() {} }); return i; };").unwrap();
    let _home = Home::new();
    art::light_by(Some("http://127.0.0.1:1/cold.jpg".into()), "Cold".into());
    let _page = mount_page();
    TimeoutFuture::new(200).await;
    let ground = query(".details-ground").expect("the page is up");
    assert_eq!(opacity(&ground), 0.0, "the ground waits for the colours");
    js_sys::eval("window.Image = window.__realImage; delete window.__realImage").unwrap();
    // Patience runs out: the relight is given up and the page opens regardless.
    TimeoutFuture::new(900).await;
    assert!(opacity(&ground) > 0.99, "the ground arrived, at {}", opacity(&ground));
}

#[wasm_bindgen_test]
async fn a_page_unmounted_without_closing_puts_home_back() {
    let opened = open_from_card();
    // Long enough for the ground to arrive and home to fade.
    TimeoutFuture::new(900).await;
    let layer = opened._home.layer.clone();
    assert!(opacity(&layer) < 0.5, "home had gone");
    opened.details.set(None);
    TimeoutFuture::new(20).await;
    assert_eq!(animation_count(&layer), 0);
    assert_eq!(opacity(&layer), 1.0);
}
