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
