//! The search screen: its pure typing state, the keys in its field, and the
//! way in from the homescreen.

use gloo_timers::future::TimeoutFuture;
use home_player_web::components::search::{SearchScreen, VoiceStatus};
use home_player_web::input::{field_key, FieldKey};
use home_player_web::model::{ActionType, Item, ItemType};
use home_player_web::nav::Direction;
use home_player_web::search_state::{BackOutcome, SearchState, DEBOUNCE_MS};
use home_player_web::App;
use leptos::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn item(id: &str) -> Item {
    Item {
        id: id.into(),
        title: id.into(),
        subtitle: None,
        item_type: ItemType::Movie,
        image_url: None,
        poster_url: None,
        logo_url: None,
        progress: None,
        metadata: serde_json::json!({}),
        action: home_player_web::model::Action { action_type: ActionType::Details, value: id.into() },
    }
}

// --- the pure state ---------------------------------------------------------

#[wasm_bindgen_test]
fn debounce_fires_after_pause() {
    assert_eq!(DEBOUNCE_MS, 350.0);
    let mut s = SearchState::default();
    assert_eq!(s.type_text("s", 0.0), None);
    assert_eq!(s.type_text("sp", 100.0), None);
    assert_eq!(s.type_text("spi", 200.0), None);
    // Nothing new typed; time passes.
    assert_eq!(s.type_text("spi", 500.0), None);
    let q = s.type_text("spi", 550.0).expect("a query 350 ms after the last key");
    assert_eq!(q.text, "spi");
    // It fires once.
    assert_eq!(s.type_text("spi", 900.0), None);
    assert_eq!(s.tick(1000.0), None);
}

#[wasm_bindgen_test]
fn voice_text_fires_immediately() {
    let mut s = SearchState::default();
    s.type_text("x", 0.0);
    let q = s.set_voice_text("Paw Patrol");
    assert_eq!(q.text, "Paw Patrol");
    assert_eq!(s.text(), "Paw Patrol");
    // The typed query that was pending never fires afterwards.
    assert_eq!(s.tick(10_000.0), None);
}

#[wasm_bindgen_test]
fn stale_wishes_dropped() {
    let mut s = SearchState::default();
    s.type_text("spi", 0.0);
    let old = s.tick(400.0).unwrap();
    s.type_text("spider", 500.0);
    let new = s.tick(900.0).unwrap();
    assert_ne!(old.id, new.id);
    assert!(!s.accept_wishes(old.id, vec![item("wish:movie:1")], false));
    assert!(!s.accept_local(old.id, vec![item("a")]));
    assert!(s.wishes().is_empty() && s.local().is_empty());
    assert!(s.accept_wishes(new.id, vec![item("wish:movie:2")], false));
    assert!(s.accept_local(new.id, vec![item("b")]));
    assert_eq!(s.wishes()[0].id, "wish:movie:2");
    assert_eq!(s.local()[0].id, "b");
}

#[wasm_bindgen_test]
fn back_clears_then_closes() {
    let mut s = SearchState::default();
    s.type_text("frost", 0.0);
    let q = s.tick(400.0).unwrap();
    s.accept_local(q.id, vec![item("a")]);
    assert_eq!(s.back(), BackOutcome::Cleared);
    assert_eq!(s.text(), "");
    assert!(s.local().is_empty());
    // An answer still in flight for the cleared text is stale now.
    assert!(!s.accept_local(q.id, vec![item("a")]));
    assert_eq!(s.back(), BackOutcome::Close);
}

#[wasm_bindgen_test]
fn nothing_found_holds_while_typing_on() {
    let mut s = SearchState::default();
    s.type_text("zz", 0.0);
    let q = s.tick(400.0).unwrap();
    s.accept_local(q.id, vec![]);
    s.accept_wishes(q.id, vec![], false);
    assert!(s.found_nothing());
    // Another key: the line stays until a newer answer says otherwise.
    s.type_text("zzz", 500.0);
    assert!(s.found_nothing(), "no blink on a keystroke");
    let q = s.tick(900.0).unwrap();
    assert!(s.found_nothing(), "nor while the query is in flight");
    s.accept_local(q.id, vec![item("a")]);
    assert!(!s.found_nothing(), "an answer with hits replaces it");
    // Emptying the field takes it away at once.
    s.type_text("", 1000.0);
    assert!(!s.found_nothing());
}

#[wasm_bindgen_test]
fn emptying_the_field_fires_nothing() {
    let mut s = SearchState::default();
    s.type_text("a", 0.0);
    assert_eq!(s.type_text("", 100.0), None);
    assert_eq!(s.tick(1000.0), None);
    assert_eq!(s.type_text("   ", 1100.0), None);
    assert_eq!(s.tick(2000.0), None);
}

#[wasm_bindgen_test]
fn one_character_searches_nothing_and_settles_nothing() {
    let mut s = SearchState::default();
    assert_eq!(s.type_text("f", 0.0), None);
    assert_eq!(s.tick(1000.0), None, "one character never fires");
    assert!(!s.found_nothing(), "and never says nothing was found");
    // Two do.
    assert_eq!(s.type_text("fr", 1100.0), None);
    assert_eq!(s.tick(1500.0).expect("two characters fire").text, "fr");
    // Back down to one: what is pending is dropped, no stale line.
    s.type_text("f", 1600.0);
    assert_eq!(s.tick(3000.0), None);
    assert!(!s.found_nothing());
    // Said aloud, a single character is no query either.
    assert_eq!(s.set_voice_text("a").text, "");
    assert!(!s.found_nothing());
}

#[wasm_bindgen_test]
fn same_ids_spots_a_changed_list() {
    use home_player_web::search_state::same_ids;
    assert!(same_ids(&[item("a"), item("b")], &[item("a"), item("b")]));
    assert!(!same_ids(&[item("a"), item("b")], &[item("b"), item("a")]));
    assert!(!same_ids(&[item("a")], &[item("a"), item("b")]));
}

// --- keys while the field has focus ------------------------------------------

#[wasm_bindgen_test]
fn field_keys_leave_typing_alone() {
    for empty in [false, true] {
        assert_eq!(field_key("ArrowDown", empty), FieldKey::Dir(Direction::Down));
        assert_eq!(field_key("Enter", empty), FieldKey::Dir(Direction::Down));
        assert_eq!(field_key("Escape", empty), FieldKey::Dir(Direction::Back));
        assert_eq!(field_key("BrowserBack", empty), FieldKey::Dir(Direction::Back));
        assert_eq!(field_key("BrowserHome", empty), FieldKey::Dir(Direction::Home));
        assert_eq!(field_key("ArrowUp", empty), FieldKey::Swallow);
        for typed in ["a", "i", "k", " ", "ArrowLeft", "ArrowRight"] {
            assert_eq!(field_key(typed, empty), FieldKey::Type, "{typed}");
        }
    }
}

#[wasm_bindgen_test]
fn the_remotes_delete_key_is_back_in_the_field() {
    // Its Back button sends "Delete": it clears, then closes (the state
    // decides which), so it must always reach the app.
    assert_eq!(field_key("Delete", false), FieldKey::Dir(Direction::Back));
    assert_eq!(field_key("Delete", true), FieldKey::Dir(Direction::Back));
}

#[wasm_bindgen_test]
fn backspace_edits_until_the_field_is_empty_then_it_is_back() {
    assert_eq!(field_key("Backspace", false), FieldKey::Type);
    assert_eq!(field_key("Backspace", true), FieldKey::Dir(Direction::Back));
}

#[wasm_bindgen_test]
fn back_clears_a_filled_field_then_closes() {
    use home_player_web::search_state::{BackOutcome, SearchState};
    let mut s = SearchState::default();
    s.type_text("frost", 0.0);
    assert_eq!(s.back(), BackOutcome::Cleared);
    assert_eq!(s.back(), BackOutcome::Close);
}

#[wasm_bindgen_test]
fn voice_keys_parse() {
    assert_eq!(Direction::from_str("voice"), Some(Direction::Voice));
    assert_eq!(Direction::from_str("voice-end"), None, "no release event any more");
}

// --- the screen -------------------------------------------------------------

fn container() -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let c = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    c.set_class_name("standalone");
    doc.body().unwrap().append_child(&c).unwrap();
    c
}

/// Answer /search/local and /search/wishes from canned bodies.
fn stub_search(local: &str, wishes: &str) {
    let g = js_sys::global();
    js_sys::Reflect::set(&g, &"__localBody".into(), &local.into()).unwrap();
    js_sys::Reflect::set(&g, &"__wishBody".into(), &wishes.into()).unwrap();
    js_sys::eval(
        r#"
        window.__realFetch = window.__realFetch || window.fetch;
        window.__fetched = [];
        window.__waiters = [];
        window.__voiceWait = "auto";
        window.__voiceWaitDelay = 0;
        window.fetch = function (input, init) {
            const url = typeof input === "string" ? input : input.url;
            window.__fetched.push(url);
            const body = url.includes("/search/wishes") ? window.__wishBody
                : url.includes("/search/local") ? window.__localBody : "[]";
            return Promise.resolve(new Response(body, { status: 200, headers: { "content-type": "application/json" } }));
        };
        "#,
    )
    .unwrap();
}

fn unstub_fetch() {
    js_sys::eval("window.fetch = window.__realFetch;").unwrap();
}

#[wasm_bindgen_test]
async fn wishes_unavailable_shows_note_and_keeps_home_group() {
    home_player_web::i18n::set_language("sv");
    stub_search(
        r#"{"items":[{"id":"jellyfin:movie:1","title":"Frost","type":"movie","action":{"type":"details","value":"x"}}]}"#,
        r#"{"items":[],"unavailable":true}"#,
    );
    let c = container();
    leptos::mount_to(c.clone(), || {
        view! {
            <SearchScreen base="http://b".to_string() caps=vec![] initial="frost".to_string()
                voice=create_rw_signal(VoiceStatus::Idle)
                on_close=Callback::new(|_| {}) />
        }
    });
    TimeoutFuture::new(DEBOUNCE_MS as u32 + 250).await;
    unstub_fetch();
    let fetched = js_sys::Array::from(&js_sys::eval("window.__fetched").unwrap());
    let urls: Vec<String> = fetched.iter().filter_map(|v| v.as_string()).collect();
    // gloo-net leaves a trailing `&` where its own (empty) query params go.
    let asked = |prefix: &str| urls.iter().any(|u| u.trim_end_matches('&') == prefix);
    assert!(asked("http://b/search/local?q=frost"), "{urls:?}");
    assert!(asked("http://b/search/wishes?q=frost"), "{urls:?}");
    let home = c.query_selector("[data-testid=search-home]").unwrap().expect("the Hemma group stays");
    assert!(home.text_content().unwrap().contains("Hemma"));
    assert!(home.query_selector("[data-item='jellyfin:movie:1']").unwrap().is_some());
    let note = c.query_selector("[data-testid=search-wishes-unavailable]").unwrap().expect("a note");
    assert_eq!(note.text_content().unwrap(), "Önskningar går inte att nå just nu");
    assert!(c.query_selector("[data-testid=search-wishable]").unwrap().is_none(), "no empty wish group");
    assert!(c.query_selector("[data-testid=search-none]").unwrap().is_none());
    c.remove();
}

#[wasm_bindgen_test]
async fn nothing_found_says_so_once() {
    home_player_web::i18n::set_language("sv");
    stub_search(r#"{"items":[]}"#, r#"{"items":[],"unavailable":false}"#);
    let c = container();
    leptos::mount_to(c.clone(), || {
        view! {
            <SearchScreen base="http://b".to_string() caps=vec![] initial="zzz".to_string()
                voice=create_rw_signal(VoiceStatus::Idle)
                on_close=Callback::new(|_| {}) />
        }
    });
    TimeoutFuture::new(DEBOUNCE_MS as u32 + 250).await;
    unstub_fetch();
    let none = c.query_selector("[data-testid=search-none]").unwrap().expect("one line");
    assert_eq!(none.text_content().unwrap(), "Inget hittades för “zzz”");
    assert!(c.query_selector("[data-testid=search-home]").unwrap().is_none());
    c.remove();
}

#[wasm_bindgen_test]
fn voice_status_shows_its_line() {
    home_player_web::i18n::set_language("sv");
    let c = container();
    let voice = create_rw_signal(VoiceStatus::Listening);
    leptos::mount_to(c.clone(), move || {
        view! {
            <SearchScreen base="http://127.0.0.1:1".to_string() caps=vec![] initial=String::new()
                voice on_close=Callback::new(|_| {}) />
        }
    });
    let text = || c.query_selector("[data-testid=search-voice]").unwrap().map(|e| e.text_content().unwrap());
    assert_eq!(text().as_deref(), Some("Lyssnar…"));
    voice.set(VoiceStatus::Unavailable);
    assert_eq!(text().as_deref(), Some("Röst otillgänglig just nu"));
    voice.set(VoiceStatus::Idle);
    assert_eq!(text(), None);
    c.remove();
}

// --- the way in, through the whole app ----------------------------------------

thread_local! {
    static APP: Cell<bool> = const { Cell::new(false) };
}

/// One App per page: each mount installs its own window key listeners.
fn app() -> web_sys::Element {
    // A screen mounted on its own above may still be up, with its field focused.
    let strays = gloo_utils::document().query_selector_all(".standalone").unwrap();
    for i in 0..strays.length() {
        strays.item(i).unwrap().dyn_into::<web_sys::Element>().unwrap().remove();
    }
    if !APP.get() {
        APP.set(true);
        let win = web_sys::window().unwrap();
        js_sys::Reflect::set(&win, &"__HOMEPLAYER_BACKEND__".into(), &"http://127.0.0.1:1".into()).unwrap();
        // One row with one card and no hero; nothing else answers.
        js_sys::eval(r#"
            window.__realFetch = window.__realFetch || window.fetch;
            window.fetch = function (input) {
                const url = typeof input === "string" ? input : input.url;
                if (new URL(url).pathname !== "/rows") return Promise.reject(new TypeError("offline"));
                const body = '[{"id":"r","title":"R","card_style":"poster","priority":1,"items":[{"id":"x","title":"X","type":"app","action":{"type":"exec","value":"x"}}]}]';
                return Promise.resolve(new Response(body, { status: 200, headers: { "content-type": "application/json" } }));
            };
        "#).unwrap();
        let c = container();
        c.set_class_name("");
        c.set_id("search-app");
        leptos::mount_to(c, || view! { <App /> });
    }
    gloo_utils::document().get_element_by_id("search-app").unwrap()
}

/// Dispatch a keydown at whatever has focus; true if the app cancelled it.
fn key(k: &str) -> bool {
    js_sys::eval(&format!(
        r#"(function () {{
            const e = new KeyboardEvent("keydown", {{ key: {k:?}, bubbles: true, cancelable: true }});
            (document.activeElement || document.body).dispatchEvent(e);
            return e.defaultPrevented;
        }})()"#
    ))
    .unwrap()
    .as_bool()
    .unwrap()
}

fn home() {
    js_sys::eval(r#"window.__HOMEPLAYER_INPUT__({ dir: "home", source: "test" })"#).unwrap();
}

fn field(root: &web_sys::Element) -> Option<web_sys::HtmlInputElement> {
    root.query_selector("[data-testid=search-field]").unwrap().map(|e| e.dyn_into().unwrap())
}

#[wasm_bindgen_test]
async fn printable_key_opens_search_with_char() {
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    assert!(field(&root).is_none(), "search starts shut");
    assert!(key("f"), "the letter is taken");
    TimeoutFuture::new(50).await;
    let input = field(&root).expect("search opened");
    assert_eq!(input.value(), "f");
    let active = gloo_utils::document().active_element().unwrap();
    assert_eq!(active, input.clone().into(), "the field has focus");
    home();
    TimeoutFuture::new(50).await;
    assert!(field(&root).is_none(), "Home closes it");
}

#[wasm_bindgen_test]
async fn backspace_in_field_edits_not_back() {
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    key("f");
    TimeoutFuture::new(50).await;
    let input = field(&root).expect("search opened");
    // A synthetic key never edits a field itself, so the edit is played out
    // the way the browser would after an uncancelled Backspace.
    assert!(!key("Backspace"), "Backspace is left to the field");
    input.set_value("");
    // Real input events bubble, and Leptos listens for them higher up.
    js_sys::eval(r#"document.activeElement.dispatchEvent(new Event("input", { bubbles: true }))"#).unwrap();
    TimeoutFuture::new(50).await;
    let input = field(&root).expect("still open after Backspace");
    assert_eq!(input.value(), "");
    // Escape is Back: on an empty field it closes search.
    assert!(key("Escape"));
    TimeoutFuture::new(50).await;
    assert!(field(&root).is_none(), "Back on an empty field closes");
}

/// The household remote's Back key sends "Delete": in the field it clears
/// what was typed, then a second press closes search.
#[wasm_bindgen_test]
async fn delete_in_field_clears_then_closes() {
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    key("f");
    TimeoutFuture::new(50).await;
    assert_eq!(field(&root).expect("search opened").value(), "f");
    assert!(key("Delete"), "the app takes it");
    TimeoutFuture::new(50).await;
    assert_eq!(field(&root).expect("still open").value(), "", "the first Delete clears");
    assert!(key("Delete"));
    TimeoutFuture::new(50).await;
    assert!(field(&root).is_none(), "the second closes");
}

/// Backspace on an empty field has nothing to edit and is Back.
#[wasm_bindgen_test]
async fn backspace_on_an_empty_field_closes() {
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    key("f");
    TimeoutFuture::new(50).await;
    let input = field(&root).expect("search opened");
    input.set_value("");
    js_sys::eval(r#"document.activeElement.dispatchEvent(new Event("input", { bubbles: true }))"#).unwrap();
    TimeoutFuture::new(50).await;
    assert!(key("Backspace"));
    TimeoutFuture::new(50).await;
    assert!(field(&root).is_none(), "Backspace on empty closes");
}

#[wasm_bindgen_test]
async fn the_search_button_opens_search() {
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    let button = root
        .query_selector("[data-testid=search-button]")
        .unwrap()
        .expect("a search button on the homescreen")
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    button.click();
    TimeoutFuture::new(50).await;
    assert_eq!(field(&root).expect("search opened").value(), "");
    home();
    TimeoutFuture::new(50).await;
}

/// With no hero, Up off the first row reaches the button, and the row's card
/// stops looking focused.
#[wasm_bindgen_test]
async fn the_search_button_takes_the_look_of_focus_from_the_row() {
    let root = app();
    let card = || root.query_selector("[data-testid=card-poster][data-item=x]").unwrap();
    for _ in 0..40 {
        if card().is_some() { break }
        TimeoutFuture::new(50).await;
    }
    home();
    TimeoutFuture::new(50).await;
    let card = card().expect("the row rendered");
    assert!(card.class_list().contains("focused"), "the row's first card starts focused");
    js_sys::eval(r#"window.__HOMEPLAYER_INPUT__({ dir: "up", source: "test" })"#).unwrap();
    TimeoutFuture::new(50).await;
    let button = root.query_selector("[data-testid=search-button]").unwrap().unwrap();
    assert!(button.class_list().contains("focused"));
    assert!(!card.class_list().contains("focused"), "only the button looks focused");
    js_sys::eval(r#"window.__HOMEPLAYER_INPUT__({ dir: "down", source: "test" })"#).unwrap();
    TimeoutFuture::new(50).await;
    assert!(card.class_list().contains("focused"));
}

#[wasm_bindgen_test]
fn search_url_encodes_the_query() {
    use home_player_web::api::search_url;
    assert_eq!(search_url("http://b/", "local", "Frost 2"), "http://b/search/local?q=Frost%202");
    assert_eq!(search_url("http://b", "wishes", "spider-man & co"), "http://b/search/wishes?q=spider-man%20%26%20co");
}

#[wasm_bindgen_test]
async fn the_remote_walks_field_and_groups() {
    use home_player_web::components::search::press;
    home_player_web::i18n::set_language("sv");
    stub_search(
        r#"{"items":[{"id":"a","title":"A","type":"movie","action":{"type":"details","value":"x"}},
                     {"id":"b","title":"B","type":"game","action":{"type":"details","value":"x"}}]}"#,
        r#"{"items":[{"id":"wish:movie:1","title":"W","type":"upcoming","metadata":{"wish_state":"wishable"},"action":{"type":"details","value":"x"}}],"unavailable":false}"#,
    );
    let c = container();
    let closed = create_rw_signal(false);
    leptos::mount_to(c.clone(), move || {
        view! {
            <SearchScreen base="http://b".to_string() caps=vec![] initial="frost".to_string()
                voice=create_rw_signal(VoiceStatus::Idle)
                on_close=Callback::new(move |_| closed.set(true)) />
        }
    });
    TimeoutFuture::new(DEBOUNCE_MS as u32 + 250).await;
    unstub_fetch();
    let active = || {
        let a = gloo_utils::document().active_element().unwrap();
        a.get_attribute("data-nav").unwrap_or_else(|| a.class_name())
    };
    assert_eq!(active(), "search-field", "focus starts in the field");
    press(Direction::Down);
    assert_eq!(active(), "a");
    press(Direction::Right);
    assert_eq!(active(), "b");
    press(Direction::Right);
    assert_eq!(active(), "b", "stops at the end");
    press(Direction::Down);
    assert_eq!(active(), "wish:movie:1", "into the wishes, at the nearest card");
    press(Direction::Up);
    assert_eq!(active(), "a");
    press(Direction::Up);
    assert_eq!(active(), "search-field");
    press(Direction::Down);
    press(Direction::Back);
    assert_eq!(active(), "search-field", "Back from a result goes up to the field");
    let field = c.query_selector("[data-testid=search-field]").unwrap().unwrap()
        .dyn_into::<web_sys::HtmlInputElement>().unwrap();
    assert_eq!(field.value(), "frost", "and keeps what was typed");
    press(Direction::Back);
    assert_eq!(field.value(), "", "Back in the field clears it");
    assert!(c.query_selector("[data-testid=search-home]").unwrap().is_none());
    assert!(!closed.get_untracked());
    press(Direction::Back);
    assert!(closed.get_untracked(), "Back on an empty field closes");
    c.remove();
}

// --- voice --------------------------------------------------------------------

/// Answer /voice/* (and searches, with nothing) over whatever fetch is up.
/// `stop` is the body /voice/stop answers, or None to never answer; `start`
/// is /voice/start's status.
fn stub_voice(start: u16, stop: Option<&str>) {
    let g = js_sys::global();
    js_sys::Reflect::set(&g, &"__voiceStop".into(), &stop.map(JsValue::from).unwrap_or(JsValue::NULL)).unwrap();
    js_sys::Reflect::set(&g, &"__voiceStart".into(), &JsValue::from(start)).unwrap();
    js_sys::eval(
        r#"
        window.__underVoice = window.fetch;
        window.__fetched = [];
        window.__waiters = [];
        window.__voiceWait = "auto";
        window.__voiceWaitDelay = 0;
        window.fetch = function (input, init) {
            const url = typeof input === "string" ? input : input.url;
            window.__fetched.push(url);
            const json = (body, status) => Promise.resolve(new Response(body,
                { status: status || 200, headers: { "content-type": "application/json" } }));
            if (url.includes("/voice/start")) {
                return new Promise((resolve) => setTimeout(() => {
                    window.__fetched.push("start-answered");
                    resolve(new Response(window.__voiceStartBody || null, { status: window.__voiceStart }));
                }, window.__voiceStartDelay || 0));
            }
            if (url.includes("/voice/wait")) {
                // "auto": the recording ends by itself after __voiceWaitDelay;
                // "hold": only a finish ends it; "fail": 503.
                if (window.__voiceWait === "fail") return Promise.resolve(new Response(null, { status: 503 }));
                return new Promise((resolve) => {
                    window.__waiters.push(() => resolve(new Response(null, { status: 204 })));
                    if (window.__voiceWait === "auto") {
                        setTimeout(() => { window.__fetched.push("wait-ended"); window.__waiters.splice(0).forEach((f) => f()); }, window.__voiceWaitDelay || 0);
                    }
                });
            }
            if (url.includes("/voice/finish")) {
                window.__waiters.splice(0).forEach((f) => f());
                return Promise.resolve(new Response(null, { status: 204 }));
            }
            if (url.includes("/voice/stop")) {
                return window.__voiceStop === null ? new Promise(() => {}) : json(window.__voiceStop);
            }
            if (url.includes("/search/wishes")) return json('{"items":[],"unavailable":false}');
            if (url.includes("/search/local")) return json(window.__voiceLocal || '{"items":[]}');
            return window.__underVoice(input, init);
        };
        "#,
    )
    .unwrap();
}

fn unstub_voice() {
    js_sys::eval("window.fetch = window.__underVoice; window.__voiceStartDelay = 0; window.__voiceStartBody = null; window.__voiceWaitDelay = 0; window.__voiceWait = 'auto'; window.__voiceLocal = null;").unwrap();
}

fn fetched() -> Vec<String> {
    js_sys::Array::from(&js_sys::eval("window.__fetched").unwrap())
        .iter()
        .filter_map(|v| v.as_string())
        .map(|u| u.trim_end_matches('&').to_string())
        .collect()
}

fn remote(dir: &str) {
    js_sys::eval(&format!(r#"window.__HOMEPLAYER_INPUT__({{ dir: {dir:?}, source: "test" }})"#)).unwrap();
}

fn voice_line(root: &web_sys::Element) -> Option<String> {
    root.query_selector("[data-testid=search-voice]").unwrap().map(|e| e.text_content().unwrap())
}

use wasm_bindgen::JsValue;

#[wasm_bindgen_test]
async fn voice_opens_search_listening() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(204, None);
    js_sys::eval(r#"window.__voiceWait = "hold""#).unwrap();
    remote("voice");
    TimeoutFuture::new(50).await;
    let input = field(&root).expect("voice opens search");
    assert_eq!(input.value(), "");
    assert_eq!(voice_line(&root).as_deref(), Some("Lyssnar…"));
    let urls = fetched();
    assert!(urls.iter().any(|u| u == "http://127.0.0.1:1/voice/start"), "{urls:?}");
    assert!(urls.iter().any(|u| u == "http://127.0.0.1:1/voice/wait"), "{urls:?}");
    home();
    TimeoutFuture::new(50).await;
    unstub_voice();
    assert!(field(&root).is_none());
}

/// The input ends by itself: Listening, then Transcribing, then the text.
#[wasm_bindgen_test]
async fn voice_wait_then_transcribes() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(204, Some(r#"{"text":"Paw Patrol"}"#));
    js_sys::eval("window.__voiceWaitDelay = 150").unwrap();
    remote("voice");
    TimeoutFuture::new(50).await;
    assert_eq!(voice_line(&root).as_deref(), Some("Lyssnar…"));
    assert!(!fetched().iter().any(|u| u.contains("/voice/stop")), "not before the recording ends");
    TimeoutFuture::new(250).await;
    let urls = fetched();
    let ended = urls.iter().position(|u| u == "wait-ended").expect("the wait ended");
    let stop = urls.iter().position(|u| u == "http://127.0.0.1:1/voice/stop").expect("then a stop");
    assert!(ended < stop, "{urls:?}");
    assert!(!urls.iter().any(|u| u.contains("/voice/finish")), "no press, no finish: {urls:?}");
    assert_eq!(field(&root).unwrap().value(), "Paw Patrol");
    assert!(urls.iter().any(|u| u == "http://127.0.0.1:1/search/local?q=Paw%20Patrol"), "{urls:?}");
    assert_eq!(voice_line(&root), None, "the voice line goes once it is heard");
    // Nothing heard the second time: the field keeps what it had.
    js_sys::eval(r#"window.__voiceStop = '{"text":""}'"#).unwrap();
    remote("voice");
    TimeoutFuture::new(300).await;
    assert_eq!(field(&root).unwrap().value(), "Paw Patrol");
    assert_eq!(voice_line(&root), None, "nothing heard is not unavailable");
    home();
    TimeoutFuture::new(50).await;
    unstub_voice();
}

/// A second press ends the listening now, through the same chain; a third
/// while it transcribes is ignored.
#[wasm_bindgen_test]
async fn second_voice_press_finishes_listening() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(204, Some(r#"{"text":"Frost"}"#));
    js_sys::eval(r#"window.__voiceWait = "hold""#).unwrap();
    remote("voice");
    TimeoutFuture::new(50).await;
    assert!(!fetched().iter().any(|u| u.contains("/voice/finish")));
    remote("voice");
    TimeoutFuture::new(100).await;
    let urls = fetched();
    let count = |p: &str| urls.iter().filter(|u| u.ends_with(p)).count();
    assert_eq!(count("/voice/finish"), 1, "{urls:?}");
    assert_eq!(count("/voice/start"), 1, "no second chain: {urls:?}");
    assert_eq!(count("/voice/wait"), 1, "{urls:?}");
    assert_eq!(count("/voice/stop"), 1, "{urls:?}");
    assert_eq!(field(&root).unwrap().value(), "Frost");
    home();
    TimeoutFuture::new(50).await;
    unstub_voice();
}

/// While the text is on its way a press does nothing.
#[wasm_bindgen_test]
async fn voice_press_while_transcribing_is_ignored() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(204, None); // /voice/stop never answers
    remote("voice");
    TimeoutFuture::new(60).await;
    assert_eq!(voice_line(&root), None, "transcribing shows no line");
    let before = fetched().len();
    remote("voice");
    TimeoutFuture::new(60).await;
    assert_eq!(fetched().len(), before, "nothing sent: {:?}", fetched());
    home();
    TimeoutFuture::new(50).await;
    unstub_voice();
}

#[wasm_bindgen_test]
async fn voice_wait_timeout_shows_unavailable_and_field_works() {
    use home_player_web::components::search::set_voice_timing;
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    set_voice_timing(150, 8000);
    stub_voice(204, None);
    js_sys::eval(r#"window.__voiceWait = "hold""#).unwrap();
    remote("voice");
    TimeoutFuture::new(250).await;
    assert_eq!(voice_line(&root).as_deref(), Some("Röst otillgänglig just nu"));
    let input = field(&root).expect("search stays open");
    assert_eq!(input.value(), "", "the field stays empty");
    // Typing still works.
    input.set_value("frost");
    input.focus().unwrap();
    js_sys::eval(r#"document.activeElement.dispatchEvent(new Event("input", { bubbles: true }))"#).unwrap();
    TimeoutFuture::new(DEBOUNCE_MS as u32 + 100).await;
    assert!(fetched().iter().any(|u| u == "http://127.0.0.1:1/search/local?q=frost"), "{:?}", fetched());
    set_voice_timing(10_000, 8000);
    home();
    TimeoutFuture::new(50).await;
    unstub_voice();
}

#[wasm_bindgen_test]
async fn voice_stop_timeout_shows_unavailable() {
    use home_player_web::components::search::set_voice_timing;
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    set_voice_timing(10_000, 150);
    stub_voice(204, None);
    remote("voice");
    TimeoutFuture::new(250).await;
    assert_eq!(voice_line(&root).as_deref(), Some("Röst otillgänglig just nu"));
    assert!(field(&root).is_some());
    set_voice_timing(10_000, 8000);
    home();
    TimeoutFuture::new(50).await;
    unstub_voice();
}

#[wasm_bindgen_test]
async fn voice_unavailable_when_the_microphone_cannot_start() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(503, None);
    remote("voice");
    TimeoutFuture::new(80).await;
    assert_eq!(voice_line(&root).as_deref(), Some("Röst otillgänglig just nu"));
    assert!(field(&root).is_some());
    home();
    TimeoutFuture::new(50).await;
    unstub_voice();
}

/// With no `voice` configured the key just opens search, without a note.
#[wasm_bindgen_test]
async fn voice_not_configured_just_opens_search() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(503, None);
    js_sys::eval(r#"window.__voiceStartBody = '{"detail":"voice not configured"}'"#).unwrap();
    remote("voice");
    TimeoutFuture::new(120).await;
    assert!(field(&root).is_some(), "search is open");
    assert_eq!(voice_line(&root), None, "and says nothing about voice");
    home();
    TimeoutFuture::new(50).await;
    unstub_voice();
}

/// What was said goes to the field, so a wish's details over it give way.
#[wasm_bindgen_test]
async fn voice_text_closes_a_wishs_details() {
    use home_player_web::components::search::voice_text;
    home_player_web::i18n::set_language("sv");
    stub_search(
        r#"{"items":[]}"#,
        r#"{"items":[{"id":"wish:movie:1","title":"W","type":"upcoming","metadata":{"wish_state":"wishable"},"action":{"type":"details","value":"x"}}],"unavailable":false}"#,
    );
    let c = container();
    leptos::mount_to(c.clone(), move || {
        view! {
            <SearchScreen base="http://b".to_string() caps=vec![] initial="wi".to_string()
                voice=create_rw_signal(VoiceStatus::Idle)
                on_close=Callback::new(|_| {}) />
        }
    });
    TimeoutFuture::new(DEBOUNCE_MS as u32 + 250).await;
    c.query_selector("[data-nav='wish:movie:1']").unwrap().unwrap()
        .dyn_into::<web_sys::HtmlElement>().unwrap().click();
    assert!(c.query_selector("[data-testid=wish-details]").unwrap().is_some());
    assert!(voice_text("Frost"));
    assert!(c.query_selector("[data-testid=wish-details]").unwrap().is_none());
    unstub_fetch();
    c.remove();
}

/// A second press before the start answered: the finish waits for it, or it
/// would find nothing to end.
#[wasm_bindgen_test]
async fn a_quick_second_press_finishes_only_after_the_start_answers() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(204, Some(r#"{"text":"Bluey"}"#));
    js_sys::eval(r#"window.__voiceStartDelay = 150; window.__voiceWait = "hold""#).unwrap();
    remote("voice");
    TimeoutFuture::new(10).await;
    remote("voice");
    TimeoutFuture::new(60).await;
    assert!(!fetched().iter().any(|u| u.contains("/voice/finish")), "no finish before the start answered: {:?}", fetched());
    TimeoutFuture::new(250).await;
    let urls = fetched();
    let answered = urls.iter().position(|u| u == "start-answered").expect("the start answered");
    let finish = urls.iter().position(|u| u == "http://127.0.0.1:1/voice/finish").expect("then a finish");
    assert!(answered < finish, "{urls:?}");
    assert_eq!(field(&root).unwrap().value(), "Bluey");
    home();
    TimeoutFuture::new(50).await;
    unstub_voice();
}

/// Back while listening discards the result of the chain it leaves behind.
#[wasm_bindgen_test]
async fn a_cancelled_listen_ignores_its_late_result() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(204, Some(r#"{"text":"Late"}"#));
    js_sys::eval(r#"window.__voiceWait = "hold""#).unwrap();
    remote("voice");
    TimeoutFuture::new(50).await;
    home();
    TimeoutFuture::new(50).await;
    // The stale wait resolves now.
    js_sys::eval("window.__waiters.splice(0).forEach((f) => f())").unwrap();
    TimeoutFuture::new(100).await;
    assert!(field(&root).is_none(), "search stayed closed");
    assert!(!fetched().iter().any(|u| u.contains("search/local?q=Late")), "{:?}", fetched());
    unstub_voice();
}

/// Search closing while listening stops the microphone, with or without the
/// start's answer in yet.
#[wasm_bindgen_test]
async fn closing_search_while_listening_stops_the_recording() {
    home_player_web::i18n::set_language("sv");
    app();
    home();
    TimeoutFuture::new(50).await;
    for delay in [0, 150] {
        stub_voice(204, None);
        js_sys::eval(r#"window.__voiceWait = "hold""#).unwrap();
        js_sys::eval(&format!("window.__voiceStartDelay = {delay}")).unwrap();
        remote("voice");
        TimeoutFuture::new(50).await;
        home();
        TimeoutFuture::new(250).await;
        let urls = fetched();
        let answered = urls.iter().position(|u| u == "start-answered").expect("the start answered");
        let stop = urls.iter().position(|u| u == "http://127.0.0.1:1/voice/stop")
            .unwrap_or_else(|| panic!("closing stops the recording (delay {delay}): {urls:?}"));
        assert!(answered < stop, "{urls:?}");
        unstub_voice();
    }
}

/// A film's page opened from search, search under it: Voice brings search to
/// the front, listening; Back puts it away and the page is still there.
#[wasm_bindgen_test]
async fn voice_raises_search_over_a_page_opened_from_it() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(204, None);
    js_sys::eval(r#"window.__voiceWait = "hold""#).unwrap();
    js_sys::eval(r#"window.__voiceLocal = '{"items":[{"id":"jellyfin:movie:9","title":"Frost","type":"movie","action":{"type":"url","value":"/play/jellyfin/9"}}]}'"#).unwrap();
    key("f");
    key("r");
    TimeoutFuture::new(DEBOUNCE_MS as u32 + 150).await;
    root.query_selector(".search-screen [data-nav='jellyfin:movie:9']").unwrap().expect("a result")
        .dyn_into::<web_sys::HtmlElement>().unwrap().click();
    TimeoutFuture::new(100).await;
    assert!(root.query_selector(".details-page").unwrap().is_some(), "the film's page opened");
    let screen = || root.query_selector("[data-testid=search-screen]").unwrap().expect("search still open under it");
    assert!(!screen().class_list().contains("over"));
    remote("voice");
    TimeoutFuture::new(50).await;
    assert!(screen().class_list().contains("over"), "search comes to the front");
    assert_eq!(voice_line(&root).as_deref(), Some("Lyssnar…"));
    remote("back");
    TimeoutFuture::new(50).await;
    // Back in the field: it had "f", so the first Back clears it.
    remote("back");
    TimeoutFuture::new(50).await;
    assert!(root.query_selector("[data-testid=search-screen]").unwrap().is_none(), "Back closes search");
    assert!(root.query_selector(".details-page").unwrap().is_some(), "the page is still there");
    home();
    TimeoutFuture::new(300).await;
    unstub_voice();
}

/// A film from search, search under it: Voice pauses the film and brings
/// search to the front; Back closes search and the film plays on.
#[wasm_bindgen_test]
async fn voice_over_a_film_from_search_pauses_and_back_resumes() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(204, None);
    js_sys::eval(r#"window.__voiceWait = "hold""#).unwrap();
    // Not a film (an app's clip), so it plays at once without a page.
    js_sys::eval(r#"window.__voiceLocal = '{"items":[{"id":"clip","title":"Clip","type":"app","action":{"type":"url","value":"http://127.0.0.1:1/clip.mp4"}}]}'"#).unwrap();
    key("c");
    key("l");
    TimeoutFuture::new(DEBOUNCE_MS as u32 + 150).await;
    root.query_selector(".search-screen [data-nav='clip']").unwrap().expect("a result")
        .dyn_into::<web_sys::HtmlElement>().unwrap().click();
    TimeoutFuture::new(100).await;
    let video = root.query_selector("video.player-video").unwrap().expect("the film is up")
        .dyn_into::<web_sys::HtmlVideoElement>().unwrap();
    js_sys::Reflect::set(&js_sys::global(), &"__fakeVideo".into(), &video).unwrap();
    js_sys::eval(r#"
        window.__pauses = 0; window.__plays = 0;
        const v = window.__fakeVideo;
        let paused = false;
        Object.defineProperty(v, "paused", { get: () => paused, configurable: true });
        v.pause = () => { paused = true; window.__pauses += 1; };
        v.play = () => { paused = false; window.__plays += 1; return Promise.resolve(); };
    "#).unwrap();
    let count = |name: &str| js_sys::eval(name).unwrap().as_f64().unwrap();
    remote("voice");
    TimeoutFuture::new(50).await;
    assert_eq!(count("window.__pauses"), 1.0, "the film pauses");
    assert!(root.query_selector("[data-testid=search-screen]").unwrap().unwrap().class_list().contains("over"));
    assert_eq!(voice_line(&root).as_deref(), Some("Lyssnar…"));
    remote("back");
    TimeoutFuture::new(50).await;
    remote("back");
    TimeoutFuture::new(50).await;
    assert!(root.query_selector("[data-testid=search-screen]").unwrap().is_none(), "Back closes search");
    assert_eq!(count("window.__plays"), 1.0, "the film plays on");
    assert!(root.query_selector("video.player-video").unwrap().is_some(), "still the film");
    home();
    TimeoutFuture::new(300).await;
    unstub_voice();
}

/// Over a film opened by voice, the remote's Delete (Back) in the empty field
/// closes search and the film plays on.
#[wasm_bindgen_test]
async fn delete_over_a_film_closes_search_and_the_film_resumes() {
    home_player_web::i18n::set_language("sv");
    let root = app();
    home();
    TimeoutFuture::new(50).await;
    stub_voice(204, None);
    js_sys::eval(r#"window.__voiceWait = "hold""#).unwrap();
    js_sys::eval(r#"window.__voiceLocal = '{"items":[{"id":"clip","title":"Clip","type":"app","action":{"type":"url","value":"http://127.0.0.1:1/clip.mp4"}}]}'"#).unwrap();
    key("c");
    key("l");
    TimeoutFuture::new(DEBOUNCE_MS as u32 + 150).await;
    root.query_selector(".search-screen [data-nav='clip']").unwrap().expect("a result")
        .dyn_into::<web_sys::HtmlElement>().unwrap().click();
    TimeoutFuture::new(100).await;
    let video = root.query_selector("video.player-video").unwrap().expect("the film is up")
        .dyn_into::<web_sys::HtmlVideoElement>().unwrap();
    js_sys::Reflect::set(&js_sys::global(), &"__fakeVideo".into(), &video).unwrap();
    js_sys::eval(r#"
        window.__plays = 0;
        const v = window.__fakeVideo;
        let paused = false;
        Object.defineProperty(v, "paused", { get: () => paused, configurable: true });
        v.pause = () => { paused = true; };
        v.play = () => { paused = false; window.__plays += 1; return Promise.resolve(); };
    "#).unwrap();
    remote("voice");
    TimeoutFuture::new(50).await;
    assert!(field(&root).is_some());
    // The remote's Back is Delete: it clears the "c", then closes.
    assert!(key("Delete"));
    TimeoutFuture::new(50).await;
    assert!(key("Delete"));
    TimeoutFuture::new(50).await;
    assert!(root.query_selector("[data-testid=search-screen]").unwrap().is_none(), "Delete closes search");
    assert_eq!(js_sys::eval("window.__plays").unwrap().as_f64().unwrap(), 1.0, "the film plays on");
    assert!(root.query_selector("video.player-video").unwrap().is_some(), "still the film");
    home();
    TimeoutFuture::new(300).await;
    unstub_voice();
}
