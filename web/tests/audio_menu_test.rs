use home_player_web::api::AudioTrack;
use home_player_web::components::audio_menu::{audio_label, audio_switchable, AudioMenu};
use leptos::Callback;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn track(index: i64, title: &str) -> AudioTrack {
    AudioTrack {
        index,
        language: Some("eng".into()),
        title: Some(title.into()),
        channels: Some(6),
        codec: Some("eac3".into()),
    }
}

// ─── audio_label (pure) ─────────────────────────────────────────────────────

#[wasm_bindgen_test]
fn label_prefers_display_title() {
    assert_eq!(
        audio_label(&track(1, "English - Dolby Digital+ - 5.1")),
        "English - Dolby Digital+ - 5.1"
    );
}

#[wasm_bindgen_test]
fn label_falls_back_to_language_then_index() {
    let mut t = track(1, "x");
    t.title = None;
    assert_eq!(audio_label(&t), "eng");
    t.language = None;
    home_player_web::i18n::set_language("en");
    assert_eq!(audio_label(&t), "Track 1");
    home_player_web::i18n::set_language("sv");
    assert_eq!(audio_label(&t), "Spår 1");
}

#[wasm_bindgen_test]
fn switchable_only_with_more_than_one_track() {
    // A single audio track leaves nothing to switch to — no picker.
    assert!(!audio_switchable(&[]));
    assert!(!audio_switchable(&[track(1, "English")]));
    assert!(audio_switchable(&[track(1, "English"), track(2, "Español")]));
}

// ─── AudioMenu DOM ──────────────────────────────────────────────────────────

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

fn mount_menu(
    container: &web_sys::HtmlElement,
    tracks: Vec<AudioTrack>,
    active: Option<i64>,
    on_select: Callback<i64>,
) {
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <AudioMenu tracks active on_select on_close=Callback::new(|_| {}) />
        }
    });
}

fn click(container: &web_sys::HtmlElement, selector: &str) {
    container
        .query_selector(selector)
        .unwrap()
        .unwrap_or_else(|| panic!("{selector} must be present"))
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap()
        .click();
}

#[wasm_bindgen_test]
fn renders_one_option_per_track_and_no_off() {
    let container = mount_container();
    mount_menu(
        &container,
        vec![track(1, "English"), track(2, "Español")],
        None,
        Callback::new(|_| {}),
    );
    assert!(container.query_selector("[data-testid='audio-option-1']").unwrap().is_some());
    assert!(container.query_selector("[data-testid='audio-option-2']").unwrap().is_some());
    // Audio cannot be turned off — no Off entry.
    assert!(container.query_selector("[data-testid='audio-off']").unwrap().is_none());
    remove_container(&container);
}

#[wasm_bindgen_test]
fn selecting_track_fires_callback_with_index() {
    let container = mount_container();
    let selected: Rc<RefCell<Vec<i64>>> = Rc::new(RefCell::new(Vec::new()));
    let selected_cb = selected.clone();
    mount_menu(
        &container,
        vec![track(1, "English"), track(2, "Español")],
        Some(1),
        Callback::new(move |idx| selected_cb.borrow_mut().push(idx)),
    );
    click(&container, "[data-testid='audio-option-2']");
    assert_eq!(*selected.borrow(), vec![2]);
    remove_container(&container);
}

#[wasm_bindgen_test]
fn active_track_is_marked() {
    let container = mount_container();
    mount_menu(
        &container,
        vec![track(1, "English"), track(2, "Español")],
        Some(2),
        Callback::new(|_| {}),
    );
    let active = container
        .query_selector("[data-testid='audio-option-2']")
        .unwrap()
        .expect("active option");
    let cls = active.get_attribute("class").unwrap_or_default();
    assert!(
        cls.split_whitespace().any(|c| c == "active"),
        "active track button must carry class 'active', got {cls:?}"
    );
    let other = container
        .query_selector("[data-testid='audio-option-1']")
        .unwrap()
        .expect("other option");
    let other_cls = other.get_attribute("class").unwrap_or_default();
    assert!(!other_cls.split_whitespace().any(|c| c == "active"));
    remove_container(&container);
}

#[wasm_bindgen_test]
fn close_button_fires_on_close() {
    let container = mount_container();
    let closed = Rc::new(Cell::new(false));
    let closed_cb = closed.clone();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <AudioMenu
                tracks=vec![track(1, "English")]
                active=None
                on_select=Callback::new(|_| {})
                on_close=Callback::new(move |_| closed_cb.set(true)) />
        }
    });
    click(&container, "[data-testid='audio-menu-close']");
    assert!(closed.get());
    remove_container(&container);
}

#[wasm_bindgen_test]
fn menu_is_swedish_and_follows_a_language_switch() {
    home_player_web::i18n::init("http://127.0.0.1:1");
    home_player_web::i18n::set_language("sv");
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <AudioMenu tracks=vec![track(1, "English")] active=Some(1)
                on_select=Callback::new(|_| {}) on_close=Callback::new(|_| {}) />
        }
    });
    let text = |sel: &str| container.query_selector(sel).unwrap().unwrap().text_content().unwrap_or_default();
    assert_eq!(text(".overlay-title"), "Ljud");
    assert_eq!(text("[data-testid='audio-menu-close']"), "Stäng");
    home_player_web::i18n::set_language("en");
    assert_eq!(text(".overlay-title"), "Audio");
    assert_eq!(text("[data-testid='audio-menu-close']"), "Close");
    home_player_web::i18n::set_language("sv");
    remove_container(&container);
}
