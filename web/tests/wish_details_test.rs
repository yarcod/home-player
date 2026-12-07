//! Wishing for a title from search: the details view, its one button, the
//! badge on the card, and the way through the search screen.

use gloo_timers::future::TimeoutFuture;
use home_player_web::components::cards::Card;
use home_player_web::components::search::{SearchScreen, VoiceStatus};
use home_player_web::components::wish_details::{self, WishDetails};
use home_player_web::model::{Action, ActionType, CardStyle, Item, ItemType};
use home_player_web::nav::Direction;
use home_player_web::search_state::DEBOUNCE_MS;
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn wish(state: &str) -> Item {
    Item {
        id: "wish:movie:27205".into(),
        title: "Inception".into(),
        subtitle: None,
        item_type: ItemType::Upcoming,
        image_url: Some("https://image.tmdb.org/t/p/w1280/back.jpg".into()),
        poster_url: Some("https://image.tmdb.org/t/p/w500/poster.jpg".into()),
        logo_url: None,
        progress: None,
        metadata: serde_json::json!({
            "wish_state": state, "tmdb_id": 27205, "year": 2010,
            "overview": "A thief who steals secrets through dreams.",
        }),
        action: Action { action_type: ActionType::Details, value: "wish:movie:27205".into() },
    }
}

fn container() -> web_sys::HtmlElement {
    let doc = gloo_utils::document();
    let c = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    c.set_class_name("standalone");
    doc.body().unwrap().append_child(&c).unwrap();
    c
}

fn mount_details(item: Item, wished: RwSignal<u32>) -> web_sys::HtmlElement {
    let c = container();
    leptos::mount_to(c.clone(), move || {
        view! {
            <WishDetails base="http://b".to_string() item
                on_wished=Callback::new(move |_| wished.update(|n| *n += 1)) />
        }
    });
    c
}

/// POST /wishes answers only when the test says so; every call is recorded.
fn stub_wishes_pending() {
    js_sys::eval(
        r#"
        window.__realFetch = window.__realFetch || window.fetch;
        window.__wishCalls = [];
        window.__answerWish = null;
        window.fetch = function (input, init) {
            const req = new Request(input, init);
            const call = { url: req.url, method: req.method, body: null };
            window.__wishCalls.push(call);
            req.text().then(b => { call.body = b; });
            return new Promise(resolve => {
                window.__answerWish = (status, body) => resolve(new Response(body,
                    { status, headers: { "content-type": "application/json" } }));
            });
        };
        "#,
    )
    .unwrap();
}

fn answer(status: u16, body: &str) {
    js_sys::eval(&format!("window.__answerWish({status}, {body:?})")).unwrap();
}

fn calls() -> u32 {
    js_sys::eval("window.__wishCalls.length").unwrap().as_f64().unwrap() as u32
}

fn unstub_fetch() {
    js_sys::eval("window.fetch = window.__realFetch;").unwrap();
}

fn button(c: &web_sys::HtmlElement) -> Option<web_sys::Element> {
    c.query_selector("[data-testid=wish-button]").unwrap()
}

fn badge(c: &web_sys::HtmlElement) -> Option<String> {
    c.query_selector("[data-testid=wish-badge]").unwrap().map(|e| e.text_content().unwrap())
}

#[wasm_bindgen_test]
fn wishable_shows_button() {
    home_player_web::i18n::set_language("sv");
    let c = mount_details(wish("wishable"), create_rw_signal(0));
    let b = button(&c).expect("an Önska button");
    assert_eq!(b.text_content().unwrap(), "Önska");
    assert!(!b.has_attribute("disabled"));
    assert_eq!(badge(&c), None);
    let text = c.text_content().unwrap();
    assert!(text.contains("Inception"), "{text}");
    assert!(text.contains("2010"), "{text}");
    assert!(text.contains("A thief who steals secrets through dreams."), "{text}");
    assert!(text.contains("En vuxen godkänner i mobilen"), "{text}");
    let art = c.query_selector("img.wish-backdrop").unwrap().expect("the backdrop");
    assert_eq!(art.get_attribute("src").unwrap(), "https://image.tmdb.org/t/p/w1280/back.jpg");
    c.remove();
}

#[wasm_bindgen_test]
fn declined_shows_nej_without_button() {
    home_player_web::i18n::set_language("sv");
    let c = mount_details(wish("declined"), create_rw_signal(0));
    assert!(button(&c).is_none());
    assert_eq!(badge(&c).as_deref(), Some("Nej"));
    c.remove();
    for (state, word) in [("requested", "Önskad"), ("approved", "Godkänd"), ("downloading", "Laddas ner")] {
        let c = mount_details(wish(state), create_rw_signal(0));
        assert!(button(&c).is_none(), "{state}");
        assert_eq!(badge(&c).as_deref(), Some(word));
        c.remove();
    }
}

#[wasm_bindgen_test]
async fn double_select_sends_one_wish() {
    home_player_web::i18n::set_language("sv");
    stub_wishes_pending();
    let wished = create_rw_signal(0);
    let c = mount_details(wish("wishable"), wished);
    assert!(wish_details::press(Direction::Select));
    assert!(wish_details::press(Direction::Select));
    TimeoutFuture::new(20).await;
    assert_eq!(calls(), 1, "one wish, however often Select is pressed");
    let call = js_sys::eval("window.__wishCalls[0]").unwrap();
    let get = |k: &str| js_sys::Reflect::get(&call, &k.into()).unwrap().as_string().unwrap();
    assert_eq!(get("url"), "http://b/wishes");
    assert_eq!(get("method"), "POST");
    let body: serde_json::Value = serde_json::from_str(&get("body")).unwrap();
    assert_eq!(body, serde_json::json!({ "media_type": "movie", "tmdb_id": 27205 }));
    assert!(button(&c).unwrap().has_attribute("disabled"), "disabled while in flight");

    answer(200, r#"{"request_id": 7, "state": "requested"}"#);
    TimeoutFuture::new(20).await;
    unstub_fetch();
    assert!(button(&c).is_none(), "the button turns into the badge");
    assert_eq!(badge(&c).as_deref(), Some("Önskad"));
    assert_eq!(wished.get_untracked(), 1);
    c.remove();
}

#[wasm_bindgen_test]
async fn failure_reenables_button() {
    home_player_web::i18n::set_language("sv");
    stub_wishes_pending();
    let wished = create_rw_signal(0);
    let c = mount_details(wish("wishable"), wished);
    wish_details::press(Direction::Select);
    TimeoutFuture::new(20).await;
    answer(503, r#"{"detail": "wishes not configured"}"#);
    TimeoutFuture::new(20).await;
    let b = button(&c).expect("the button stays");
    assert!(!b.has_attribute("disabled"), "enabled again");
    let note = c.query_selector("[data-testid=wish-failed]").unwrap().expect("a note");
    assert_eq!(note.text_content().unwrap(), "Det gick inte att önska just nu");
    assert_eq!(wished.get_untracked(), 0);
    // It can be tried again.
    wish_details::press(Direction::Select);
    TimeoutFuture::new(20).await;
    assert_eq!(calls(), 2);
    answer(200, r#"{"request_id": 8, "state": "requested"}"#);
    TimeoutFuture::new(20).await;
    unstub_fetch();
    assert!(c.query_selector("[data-testid=wish-failed]").unwrap().is_none());
    assert_eq!(badge(&c).as_deref(), Some("Önskad"));
    c.remove();
}

#[wasm_bindgen_test]
fn wish_target_comes_from_the_id() {
    use home_player_web::components::wish_details::wish_target;
    assert_eq!(wish_target(&wish("wishable")), Some(("movie", 27205)));
    let mut tv = wish("wishable");
    tv.id = "wish:tv:1399".into();
    tv.metadata = serde_json::json!({ "wish_state": "wishable" });
    assert_eq!(wish_target(&tv), Some(("tv", 1399)));
    let mut other = wish("wishable");
    other.id = "jellyfin:movie:1".into();
    assert_eq!(wish_target(&other), None);
}

#[wasm_bindgen_test]
fn a_wish_card_wears_its_state() {
    home_player_web::i18n::set_language("sv");
    for (state, want) in [("wishable", None), ("requested", Some("Önskad")), ("declined", Some("Nej"))] {
        let c = container();
        let item = wish(state);
        leptos::mount_to(c.clone(), move || {
            view! {
                <Card item base="http://b".to_string() style=CardStyle::Poster focused=Signal::derive(|| false)
                    on_click=Callback::new(|_| {}) on_hover=Callback::new(|_| {}) />
            }
        });
        let got = c.query_selector(".badge").unwrap().map(|e| e.text_content().unwrap());
        assert_eq!(got.as_deref(), want, "{state}");
        c.remove();
    }
}

// --- through the search screen ------------------------------------------------

/// Search answers with one wishable title; POST /wishes says yes.
fn stub_search_and_wish() {
    js_sys::eval(
        r#"
        window.__realFetch = window.__realFetch || window.fetch;
        window.__wishCalls = [];
        window.fetch = function (input, init) {
            const url = typeof input === "string" ? input : input.url;
            const json = body => Promise.resolve(new Response(body,
                { status: 200, headers: { "content-type": "application/json" } }));
            if (url.includes("/search/local")) return json('{"items":[]}');
            if (url.includes("/search/wishes")) return json(JSON.stringify({ unavailable: false, items: [
                { id: "wish:movie:27205", title: "Inception", type: "upcoming",
                  metadata: { wish_state: "wishable", tmdb_id: 27205, year: 2010, overview: "Dreams." },
                  action: { type: "details", value: "x" } }] }));
            window.__wishCalls.push(url);
            return json('{"request_id": 7, "state": "requested"}');
        };
        "#,
    )
    .unwrap();
}

#[wasm_bindgen_test]
async fn a_wish_from_search_marks_its_card() {
    use home_player_web::components::search::press;
    home_player_web::i18n::set_language("sv");
    stub_search_and_wish();
    let c = container();
    let closed = create_rw_signal(false);
    leptos::mount_to(c.clone(), move || {
        view! {
            <SearchScreen base="http://b".to_string() caps=vec![] initial="incep".to_string()
                voice=create_rw_signal(VoiceStatus::Idle)
                on_close=Callback::new(move |_| closed.set(true)) />
        }
    });
    TimeoutFuture::new(DEBOUNCE_MS as u32 + 250).await;
    let active = || {
        let a = gloo_utils::document().active_element().unwrap();
        a.get_attribute("data-nav").unwrap_or_else(|| a.class_name())
    };
    let details = || c.query_selector("[data-testid=wish-details]").unwrap();
    press(Direction::Down);
    assert_eq!(active(), "wish:movie:27205");
    press(Direction::Select);
    TimeoutFuture::new(20).await;
    assert!(details().is_some(), "the card opens its details");
    assert!(active().contains("wish-button"), "focus on Önska, not {}", active());
    press(Direction::Select);
    TimeoutFuture::new(50).await;
    unstub_fetch();
    assert_eq!(js_sys::eval("window.__wishCalls.length").unwrap().as_f64(), Some(1.0));
    assert_eq!(badge(&c).as_deref(), Some("Önskad"));
    press(Direction::Back);
    TimeoutFuture::new(20).await;
    assert!(details().is_none(), "Back closes the details");
    assert!(!closed.get_untracked(), "and only them");
    assert_eq!(active(), "wish:movie:27205", "focus is back on the card");
    let card_badge = c
        .query_selector("[data-testid=search-wishable] .badge")
        .unwrap()
        .map(|e| e.text_content().unwrap());
    assert_eq!(card_badge.as_deref(), Some("Önskad"), "the card shows the wish");
    c.remove();
}
