use home_player_web::components::settings::SettingsScreen;
use home_player_web::i18n;
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

const BASE: &str = "http://127.0.0.1:1";

fn storage() -> web_sys::Storage {
    gloo_utils::window().local_storage().unwrap().unwrap()
}

fn text_of(testid: &str) -> String {
    gloo_utils::document()
        .query_selector(&format!("[data-testid=\"{testid}\"]"))
        .unwrap()
        .map(|e| e.text_content().unwrap_or_default())
        .unwrap_or_default()
}

async fn tick() {
    gloo_timers::future::TimeoutFuture::new(20).await;
}

#[wasm_bindgen_test]
fn starts_in_remembered_language_without_backend() {
    storage().set_item("homeplayer.language", "en").unwrap();
    i18n::set_language("sv");
    storage().set_item("homeplayer.language", "en").unwrap();
    i18n::init(BASE);
    assert_eq!(i18n::language(), "en");
}

#[wasm_bindgen_test]
fn html_lang_follows_language() {
    i18n::init(BASE);
    i18n::set_language("sv");
    let root = gloo_utils::document().document_element().unwrap();
    assert_eq!(root.get_attribute("lang").as_deref(), Some("sv"));
    i18n::set_language("en");
    assert_eq!(root.get_attribute("lang").as_deref(), Some("en"));
}

#[wasm_bindgen_test]
async fn switch_updates_mounted_text() {
    i18n::init(BASE);
    i18n::set_language("sv");
    let _handle = mount_to(
        gloo_utils::document().body().unwrap(),
        || view! { <SettingsScreen base=BASE.to_string() /> },
    );
    tick().await;
    assert!(gloo_utils::document().body().unwrap().text_content().unwrap().contains("Inställningar"));
    i18n::set_language("en");
    tick().await;
    let body = gloo_utils::document().body().unwrap().text_content().unwrap();
    assert!(body.contains("Settings") && !body.contains("Inställningar"));
}

#[wasm_bindgen_test]
async fn settings_lists_every_language_by_its_own_name() {
    i18n::init(BASE);
    i18n::set_language("sv");
    let _handle = mount_to(
        gloo_utils::document().body().unwrap(),
        || view! { <SettingsScreen base=BASE.to_string() /> },
    );
    tick().await;
    assert_eq!(text_of("language-button").trim(), "Svenska");
    gloo_utils::document()
        .query_selector("[data-testid=\"language-button\"]").unwrap().unwrap()
        .unchecked_into::<web_sys::HtmlElement>().click();
    tick().await;
    let items = gloo_utils::document().query_selector_all("[data-testid=\"language-list\"] [role=menuitemradio]").unwrap();
    let names: Vec<String> = (0..items.length())
        .map(|i| items.item(i).unwrap().text_content().unwrap().trim().to_string()).collect();
    assert!(names.contains(&"English".to_string()) && names.contains(&"Svenska".to_string()));
    for i in 0..items.length() {
        let el = items.item(i).unwrap().unchecked_into::<web_sys::Element>();
        // Each choice is marked with its own language, for the reader and the font.
        let own = if el.text_content().unwrap().trim() == "Svenska" { "sv" } else { "en" };
        assert_eq!(el.get_attribute("lang").as_deref(), Some(own));
        let checked = el.get_attribute("aria-checked").unwrap();
        assert_eq!(checked == "true", el.text_content().unwrap().trim() == "Svenska");
    }
    // Choosing English changes the screen at once, and is saved to the backend.
    js_sys::eval(r#"
        window.__puts = [];
        window.__realFetch = window.__realFetch || window.fetch;
        window.fetch = function (input, init) {
            const url = typeof input === "string" ? input : input.url;
            const method = (init && init.method) || (typeof input === "string" ? "GET" : input.method);
            if (new URL(url).pathname === "/settings" && method === "PUT") {
                const body = init && init.body !== undefined ? Promise.resolve(init.body) : input.clone().text();
                body.then((b) => window.__puts.push(b));
            }
            return Promise.resolve(new Response(null, { status: 204 }));
        };
    "#).unwrap();
    items.item(names.iter().position(|n| n == "English").unwrap() as u32).unwrap()
        .unchecked_into::<web_sys::HtmlElement>().click();
    tick().await;
    assert_eq!(i18n::language(), "en");
    assert_eq!(text_of("language-button").trim(), "English");
    let puts = js_sys::eval("JSON.stringify(window.__puts)").unwrap().as_string().unwrap();
    js_sys::eval("window.fetch = window.__realFetch").unwrap();
    assert_eq!(puts, r#"["{\"language\":\"en\"}"]"#);
}
