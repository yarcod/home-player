use home_player_web::api::{Notice, UpdateStatus};
use home_player_web::i18n;
use home_player_web::components::update_notice::UpdateNotice;
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn notice(code: &str, message: &str) -> Notice {
    Notice { code: code.into(), message: message.into() }
}

fn mount(notice: RwSignal<Option<Notice>>) -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container =
        doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    leptos::mount_to(container.clone(), move || {
        view! { <UpdateNotice notice=notice.into() /> }
    });
    container
}

fn shown(container: &web_sys::HtmlElement) -> Option<web_sys::Element> {
    container.query_selector("[data-testid=update-notice]").unwrap()
}

#[wasm_bindgen_test]
fn status_parses_a_notice_and_a_null() {
    let some: UpdateStatus = serde_json::from_str(r#"{"notice": {"code": "rolled-back", "message": "Latest update was rolled back"}}"#).unwrap();
    assert_eq!(some.notice, Some(notice("rolled-back", "Latest update was rolled back")));
    let none: UpdateStatus = serde_json::from_str(r#"{"notice": null}"#).unwrap();
    assert_eq!(none.notice, None);
}

#[wasm_bindgen_test]
fn renders_nothing_without_a_notice() {
    let container = mount(create_rw_signal(None));
    assert!(shown(&container).is_none());
}

#[wasm_bindgen_test]
fn shows_the_text_when_there_is_a_notice() {
    i18n::set_language("en");
    let container = mount(create_rw_signal(Some(notice("no-new-builds", "No new updates for 3 nights"))));
    let el = shown(&container).expect("notice should render");
    assert_eq!(el.text_content().unwrap(), "No new updates for 3 nights");
}

#[wasm_bindgen_test]
fn speaks_swedish_and_follows_the_language() {
    i18n::init("http://127.0.0.1:1");
    i18n::set_language("sv");
    let container = mount(create_rw_signal(Some(notice("rolled-back", "Latest update was rolled back"))));
    let el = shown(&container).unwrap();
    assert_eq!(el.text_content().unwrap(), "Den senaste uppdateringen rullades tillbaka");
    i18n::set_language("en");
    assert_eq!(el.text_content().unwrap(), "Latest update was rolled back");
}

#[wasm_bindgen_test]
fn an_unknown_code_shows_the_backends_own_text() {
    i18n::set_language("sv");
    let container = mount(create_rw_signal(Some(notice("from-the-future", "Something odd"))));
    assert_eq!(shown(&container).unwrap().text_content().unwrap(), "Something odd");
}

#[wasm_bindgen_test]
fn takes_no_focus_and_is_not_a_target() {
    let container = mount(create_rw_signal(Some(notice("waiting", "Update waiting for 3 nights"))));
    let el = shown(&container).unwrap();
    assert!(el.get_attribute("tabindex").is_none());
    assert!(el.get_attribute("data-nav").is_none());
    assert!(container.query_selector("button, a, input, [tabindex]").unwrap().is_none());
}

#[wasm_bindgen_test]
fn appears_and_goes_as_the_notice_changes() {
    let notice = create_rw_signal(None);
    let container = mount(notice);
    notice.set(Some(self::notice("rolled-back", "Latest update was rolled back")));
    assert!(shown(&container).is_some());
    notice.set(None);
    assert!(shown(&container).is_none());
}
