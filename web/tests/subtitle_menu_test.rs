use home_player_web::api::SubtitleTrack;
use home_player_web::components::subtitle_menu::{subtitle_label, SubtitleMenu};
use leptos::Callback;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn text_track(index: i64, title: &str) -> SubtitleTrack {
    SubtitleTrack {
        index,
        language: Some("eng".into()),
        title: Some(title.into()),
        codec: Some("subrip".into()),
        is_text: true,
        url: Some(format!("/stream/jellyfin/Videos/i/ms/Subtitles/{index}/Stream.vtt")),
    }
}

fn bitmap_track(index: i64) -> SubtitleTrack {
    SubtitleTrack {
        index,
        language: None,
        title: Some("Undefined - DVDSUB".into()),
        codec: Some("DVDSUB".into()),
        is_text: false,
        url: None,
    }
}

// ─── subtitle_label (pure) ──────────────────────────────────────────────────

#[wasm_bindgen_test]
fn label_prefers_display_title() {
    assert_eq!(subtitle_label(&text_track(2, "English - SUBRIP")), "English - SUBRIP");
}

#[wasm_bindgen_test]
fn label_falls_back_to_language_then_index() {
    let mut t = text_track(2, "x");
    t.title = None;
    assert_eq!(subtitle_label(&t), "eng");
    t.language = None;
    home_player_web::i18n::set_language("en");
    assert_eq!(subtitle_label(&t), "Track 2");
    home_player_web::i18n::set_language("sv");
    assert_eq!(subtitle_label(&t), "Spår 2");
}

// ─── SubtitleMenu DOM ───────────────────────────────────────────────────────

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
    subtitles: Vec<SubtitleTrack>,
    active: Option<i64>,
    on_select: Callback<Option<i64>>,
) {
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <SubtitleMenu subtitles active on_select on_close=Callback::new(|_| {}) />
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
fn renders_off_and_one_option_per_track() {
    let container = mount_container();
    mount_menu(
        &container,
        vec![text_track(2, "English"), bitmap_track(0)],
        None,
        Callback::new(|_| {}),
    );
    assert!(container.query_selector("[data-testid='subtitle-off']").unwrap().is_some());
    assert!(container.query_selector("[data-testid='subtitle-option-2']").unwrap().is_some());
    assert!(container.query_selector("[data-testid='subtitle-option-0']").unwrap().is_some());
    remove_container(&container);
}

#[wasm_bindgen_test]
fn bitmap_track_shows_burnin_warning_text_track_does_not() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    mount_menu(
        &container,
        vec![text_track(2, "English"), bitmap_track(0)],
        None,
        Callback::new(|_| {}),
    );
    let bitmap = container
        .query_selector("[data-testid='subtitle-option-0']")
        .unwrap()
        .expect("bitmap option");
    assert!(
        bitmap.text_content().unwrap_or_default().contains("Burns in on the server"),
        "bitmap option must warn about server-side burn-in"
    );
    let text = container
        .query_selector("[data-testid='subtitle-option-2']")
        .unwrap()
        .expect("text option");
    assert!(!text.text_content().unwrap_or_default().contains("Burns in"));
    remove_container(&container);
}

#[wasm_bindgen_test]
fn selecting_track_and_off_fires_callback() {
    let container = mount_container();
    let selected: Rc<RefCell<Vec<Option<i64>>>> = Rc::new(RefCell::new(Vec::new()));
    let selected_cb = selected.clone();
    mount_menu(
        &container,
        vec![text_track(2, "English")],
        Some(2),
        Callback::new(move |idx| selected_cb.borrow_mut().push(idx)),
    );
    click(&container, "[data-testid='subtitle-option-2']");
    click(&container, "[data-testid='subtitle-off']");
    assert_eq!(*selected.borrow(), vec![Some(2), None]);
    remove_container(&container);
}

#[wasm_bindgen_test]
fn active_selection_is_marked() {
    let container = mount_container();
    mount_menu(&container, vec![text_track(2, "English")], Some(2), Callback::new(|_| {}));
    let option = container
        .query_selector("[data-testid='subtitle-option-2']")
        .unwrap()
        .expect("option");
    let cls = option.get_attribute("class").unwrap_or_default();
    assert!(
        cls.split_whitespace().any(|c| c == "active"),
        "active track button must carry class 'active', got {cls:?}"
    );
    // Off is not active while a track is selected.
    let off = container
        .query_selector("[data-testid='subtitle-off']")
        .unwrap()
        .expect("off");
    let off_cls = off.get_attribute("class").unwrap_or_default();
    assert!(!off_cls.split_whitespace().any(|c| c == "active"));
    remove_container(&container);
}

#[wasm_bindgen_test]
fn close_button_fires_on_close() {
    let container = mount_container();
    let closed = Rc::new(Cell::new(false));
    let closed_cb = closed.clone();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <SubtitleMenu
                subtitles=vec![text_track(2, "English")]
                active=None
                on_select=Callback::new(|_| {})
                on_close=Callback::new(move |_| closed_cb.set(true)) />
        }
    });
    click(&container, "[data-testid='subtitle-menu-close']");
    assert!(closed.get());
    remove_container(&container);
}

#[wasm_bindgen_test]
fn menu_is_swedish_and_follows_a_language_switch() {
    home_player_web::i18n::init("http://127.0.0.1:1");
    home_player_web::i18n::set_language("sv");
    let container = mount_container();
    mount_menu(&container, vec![bitmap_track(0)], None, Callback::new(|_| {}));
    let text = |sel: &str| container.query_selector(sel).unwrap().unwrap().text_content().unwrap_or_default();
    assert_eq!(text(".overlay-title"), "Undertexter");
    assert_eq!(text("[data-testid='subtitle-off']"), "Av");
    assert!(text("[data-testid='subtitle-option-0']").contains("Bränns in på servern"));
    assert_eq!(text("[data-testid='subtitle-menu-close']"), "Stäng");
    home_player_web::i18n::set_language("en");
    assert_eq!(text(".overlay-title"), "Subtitles");
    assert_eq!(text("[data-testid='subtitle-off']"), "Off");
    assert!(text("[data-testid='subtitle-option-0']").contains("Burns in on the server"));
    assert_eq!(text("[data-testid='subtitle-menu-close']"), "Close");
    home_player_web::i18n::set_language("sv");
    remove_container(&container);
}
