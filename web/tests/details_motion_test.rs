//! The details page's opening and closing, frame by frame: nothing the viewer
//! is looking at may be taken away before what replaces it is on screen.

use gloo_timers::future::TimeoutFuture;
use home_player_web::components::details_page::{fade_for_launch, DetailsPage};
use home_player_web::model::{Action, ActionType, Item, ItemType};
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
