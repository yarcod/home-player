use home_player_web::i18n::{self, t};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn generated_function_formats_current_language() {
    i18n::set_language("en");
    assert_eq!(t::settings_title(), "Settings");
    i18n::set_language("sv");
    assert_eq!(t::settings_title(), "Inställningar");
}
#[wasm_bindgen_test]
fn swedish_plural_forms() {
    i18n::set_language("sv");
    assert_eq!(t::common_episodes_count(1), "1 avsnitt");
    assert_eq!(t::common_minutes_count(1), "1 minut");
    assert_eq!(t::common_minutes_count(5), "5 minuter");
}
#[wasm_bindgen_test]
fn no_isolation_marks() {
    i18n::set_language("en");
    assert!(!t::common_episodes_count(3).contains('\u{2068}'));
}
#[wasm_bindgen_test]
fn unknown_language_falls_back_to_default() {
    i18n::set_language("sv");
    assert!(!i18n::set_language("de"));
    assert_eq!(i18n::language(), "sv");
}
#[wasm_bindgen_test]
fn missing_key_falls_back_to_english() {
    // `test-only-english` exists only in locales/en/common.ftl, commented as a test fixture
    i18n::set_language("sv");
    assert_eq!(i18n::tr("test-only-english", None), "English only");
}
#[wasm_bindgen_test]
fn unknown_dynamic_key_is_none() {
    assert_eq!(i18n::tr_opt("row-nope"), None);
}
#[wasm_bindgen_test]
fn every_language_is_complete_and_has_no_stale_keys() {
    for (tag, _) in i18n::LANGUAGES {
        if *tag == "en" {
            continue;
        }
        assert_eq!(i18n::missing_keys(tag), vec!["test-only-english".to_string()], "{tag}");
        assert!(i18n::stale_keys(tag).is_empty(), "{tag}");
    }
}
#[wasm_bindgen_test]
fn languages_name_themselves() {
    assert!(i18n::LANGUAGES.contains(&("sv", "Svenska")));
    assert!(i18n::LANGUAGES.contains(&("en", "English")));
}

#[wasm_bindgen_test]
fn language_survives_the_owner_that_first_touched_it() {
    i18n::forget_signal_for_test();
    // First touch happens inside an owner, which is then disposed.
    let (first, owner) = leptos::as_child_of_current_owner(|_: ()| t::settings_title())(());
    assert!(!first.is_empty());
    drop(owner);
    assert!(i18n::set_language("en"));
    assert_eq!(t::settings_title(), "Settings");
    assert_eq!(i18n::language(), "en");
    assert!(i18n::set_language("sv"));
    assert_eq!(t::settings_title(), "Inställningar");
}

fn row_with(title: &str, key: Option<&str>) -> home_player_web::model::Row {
    serde_json::from_value(serde_json::json!({
        "id": "r", "title": title, "title_key": key, "card_style": "poster", "priority": 1,
    }))
    .unwrap()
}

#[wasm_bindgen_test]
fn row_title_translates_known_key() {
    i18n::set_language("sv");
    assert_eq!(i18n::row_title(&row_with("Continue Watching", Some("row-continue-watching"))), "Fortsätt titta");
    i18n::set_language("en");
    assert_eq!(i18n::row_title(&row_with("Continue Watching", Some("row-continue-watching"))), "Continue Watching");
}

#[wasm_bindgen_test]
fn row_title_keeps_title_without_key() {
    i18n::set_language("sv");
    assert_eq!(i18n::row_title(&row_with("Mina val", None)), "Mina val");
}

#[wasm_bindgen_test]
fn row_title_keeps_title_for_unknown_key() {
    i18n::set_language("sv");
    assert_eq!(i18n::row_title(&row_with("Anime", Some("genre-anime"))), "Anime");
}

#[wasm_bindgen_test]
fn genre_translates_and_passes_unknown_through() {
    i18n::set_language("sv");
    assert_eq!(i18n::genre("Animation"), "Animerat");
    assert_eq!(i18n::genre("Science Fiction"), "Sci-fi");
    assert_eq!(i18n::genre("Anime"), "Anime");
    i18n::set_language("en");
    assert_eq!(i18n::genre("Animation"), "Animation");
}

#[wasm_bindgen_test]
fn error_uses_code_then_message() {
    i18n::set_language("sv");
    assert_eq!(i18n::error(Some("close_failed"), "Couldn't stop what's running."), "Det gick inte att stoppa det som körs.");
    assert_eq!(i18n::error(Some("brand_new"), "Fallback text"), "Fallback text");
    assert_eq!(i18n::error(None, "Plain message"), "Plain message");
}

#[wasm_bindgen_test]
fn format_date_follows_language() {
    let d = js_sys::Date::new_with_year_month_day(2026, 10, 12);
    i18n::set_language("sv");
    assert!(i18n::format_date(&d).contains("nov"), "{}", i18n::format_date(&d));
    i18n::set_language("en");
    assert!(i18n::format_date(&d).contains("Nov"), "{}", i18n::format_date(&d));
}

#[wasm_bindgen_test]
fn a_sentence_puts_its_code_token_where_the_language_does() {
    use leptos::*;
    let mount = |text: String| {
        let doc = web_sys::window().unwrap().document().unwrap();
        let el = doc.create_element("div").unwrap();
        doc.body().unwrap().append_child(&el).unwrap();
        let html: web_sys::HtmlElement = wasm_bindgen::JsCast::unchecked_into(el.clone());
        leptos::mount_to(html, move || i18n::with_code(text.clone(), "just run"));
        el
    };
    i18n::set_language("en");
    let en = mount(t::home_boot_hint("just run"));
    assert_eq!(en.query_selector("code").unwrap().unwrap().text_content().unwrap(), "just run");
    assert!(en.inner_html().contains("Start it with <code>just run</code>, then this page"), "{}", en.inner_html());
    i18n::set_language("sv");
    let sv = mount(t::home_boot_hint("just run"));
    assert!(sv.inner_html().contains("Starta den med <code>just run</code>, så återhämtar"), "{}", sv.inner_html());
}

#[wasm_bindgen_test]
fn every_language_uses_the_same_variables_as_english() {
    for (tag, _) in i18n::LANGUAGES {
        assert!(i18n::variable_mismatches(tag).is_empty(), "{tag}: {:?}", i18n::variable_mismatches(tag));
    }
}

#[wasm_bindgen_test]
fn numbers_follow_the_language() {
    i18n::set_language("en");
    assert_eq!(i18n::format_number(8.3, 1), "8.3");
    assert_eq!(i18n::format_percent(45.0), "45%");
    i18n::set_language("sv");
    assert_eq!(i18n::format_number(8.3, 1), "8,3");
    assert_eq!(i18n::format_number(10.0, 1), "10,0");
    assert_eq!(i18n::format_percent(45.0), "45\u{a0}%");
}
