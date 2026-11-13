//! Translations: Fluent files from `locales/` compiled in by `build.rs`.
//! `t::*` functions (generated) look up the current language, then English.
use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use leptos::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

include!(concat!(env!("OUT_DIR"), "/i18n_generated.rs"));

pub const DEFAULT: &str = "sv";
const FALLBACK: &str = "en";

thread_local! {
    // The language itself lives here, so it survives its signal being disposed.
    static CURRENT: RefCell<String> = RefCell::new(DEFAULT.to_string());
    static SIGNAL: Cell<Option<RwSignal<String>>> = Cell::new(None);
    static BUNDLES: RefCell<HashMap<String, FluentBundle<FluentResource>>> =
        RefCell::new(HashMap::new());
}

/// The signal that makes reads reactive. Leptos ties a signal to the owner
/// current at creation, so one first touched inside a component or effect is
/// disposed with it; when that has happened, make a fresh one from `CURRENT`.
/// `init` (called at startup, under no owner) avoids that in the app.
fn signal() -> RwSignal<String> {
    if let Some(s) = SIGNAL.with(|s| s.get()) {
        if s.try_get_untracked().is_some() {
            return s;
        }
    }
    let s = create_rw_signal(CURRENT.with(|c| c.borrow().clone()));
    SIGNAL.with(|c| c.set(Some(s)));
    s
}

const STORAGE_KEY: &str = "homeplayer.language";

fn remembered() -> Option<String> {
    gloo_utils::window().local_storage().ok()??.get_item(STORAGE_KEY).ok()?
}

fn remember(tag: &str) {
    if let Ok(Some(storage)) = gloo_utils::window().local_storage() {
        let _ = storage.set_item(STORAGE_KEY, tag);
    }
}

/// Start up: create the language signal before any component can own it, take
/// the remembered language at once (so the first frame is already right, with
/// no backend), then follow the backend's setting, now and as it changes.
pub fn init(base: &str) {
    signal();
    if let Some(tag) = remembered() {
        set_language(&tag);
    }
    let base = base.to_string();
    leptos::spawn_local({
        let base = base.clone();
        async move {
            if let Ok(tag) = crate::api::fetch_settings(&base).await {
                set_language(&tag);
            }
        }
    });
    crate::live::spawn_settings_listener(base, |tag| {
        set_language(&tag);
    });
}

#[doc(hidden)]
pub fn forget_signal_for_test() {
    SIGNAL.with(|s| s.set(None));
}

/// The current language tag. Tracked when read inside a reactive closure.
pub fn language() -> String {
    signal().get()
}

/// Switch language. False, and no change, for a tag we have no files for.
pub fn set_language(tag: &str) -> bool {
    if !LANGUAGES.iter().any(|(t, _)| *t == tag) {
        return false;
    }
    CURRENT.with(|c| *c.borrow_mut() = tag.to_string());
    signal().set(tag.to_string());
    remember(tag);
    if let Some(root) = gloo_utils::document().document_element() {
        let _ = root.set_attribute("lang", tag);
    }
    true
}

fn build_bundle(tag: &str) -> Option<FluentBundle<FluentResource>> {
    let (_, sources) = FILES.iter().find(|(t, _)| *t == tag)?;
    let langid = tag.parse().ok()?;
    let mut bundle = FluentBundle::new(vec![langid]);
    bundle.set_use_isolating(false);
    for src in *sources {
        let resource = FluentResource::try_new((*src).to_string()).ok()?;
        bundle.add_resource(resource).ok()?;
    }
    Some(bundle)
}

fn lookup(tag: &str, key: &str, args: Option<&FluentArgs>) -> Option<String> {
    BUNDLES.with(|b| {
        let mut b = b.borrow_mut();
        if !b.contains_key(tag) {
            b.insert(tag.to_string(), build_bundle(tag)?);
        }
        let bundle = &b[tag];
        let pattern = bundle.get_message(key)?.value()?;
        let mut errors = vec![];
        Some(bundle.format_pattern(pattern, args, &mut errors).into_owned())
    })
}

/// Current language, else English, else None.
fn lookup_chain(key: &str, args: Option<&FluentArgs>) -> Option<String> {
    let current = language();
    lookup(&current, key, args).or_else(|| lookup(FALLBACK, key, args))
}

/// Current language, else English, else the key itself.
pub fn tr(key: &str, args: Option<&FluentArgs>) -> String {
    lookup_chain(key, args).unwrap_or_else(|| key.to_string())
}

/// For keys sent by the backend: None when no language has it.
pub fn tr_opt(key: &str) -> Option<String> {
    lookup_chain(key, None)
}

fn keys_of(tag: &str) -> &'static [&'static str] {
    KEYS.iter().find(|(t, _)| *t == tag).map(|(_, k)| *k).unwrap_or(&[])
}

/// English keys that `tag` lacks.
pub fn missing_keys(tag: &str) -> Vec<String> {
    let have = keys_of(tag);
    keys_of(FALLBACK).iter().filter(|k| !have.contains(k)).map(|k| k.to_string()).collect()
}

/// Keys in `tag` that English lacks.
pub fn stale_keys(tag: &str) -> Vec<String> {
    let en = keys_of(FALLBACK);
    keys_of(tag).iter().filter(|k| !en.contains(k)).map(|k| k.to_string()).collect()
}

/// Keys of `tag` whose `$variables` differ from English's: a translation that
/// drops or invents one would show a wrong sentence or fail to format.
pub fn variable_mismatches(tag: &str) -> Vec<String> {
    let vars_of = |t: &str| VARIABLES.iter().find(|(l, _)| *l == t).map(|(_, m)| *m).unwrap_or(&[]);
    let en = vars_of(FALLBACK);
    vars_of(tag)
        .iter()
        .filter(|(key, vars)| en.iter().find(|(k, _)| k == key).is_some_and(|(_, ev)| ev != vars))
        .map(|(key, _)| key.to_string())
        .collect()
}

/// A row's title in the current language: the backend's key when we have it,
/// else the English title it sent.
pub fn row_title(row: &crate::model::Row) -> String {
    row.title_key.as_deref().and_then(tr_opt).unwrap_or_else(|| row.title.clone())
}

/// A genre's name in the current language, else as given. Only for display:
/// a genre used to filter stays the English name Jellyfin knows.
pub fn genre(name: &str) -> String {
    let slug = name.split(|c: char| c.is_whitespace() || c == '&').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    tr_opt(&format!("genre-{}", slug.to_lowercase())).unwrap_or_else(|| name.to_string())
}

/// A backend error in the current language: by its code (`close_failed` is
/// `error-close-failed`) when we have one, else the message it sent.
pub fn error(code: Option<&str>, message: &str) -> String {
    code.and_then(|c| tr_opt(&format!("error-{}", c.replace('_', "-"))))
        .unwrap_or_else(|| message.to_string())
}

/// A date as people write it in the current language: "12 nov. 2026" in
/// Swedish, "Nov 12, 2026" in English.
pub fn format_date(d: &js_sys::Date) -> String {
    let options = js_sys::Object::new();
    for (key, value) in [("day", "numeric"), ("month", "short"), ("year", "numeric")] {
        let _ = js_sys::Reflect::set(&options, &key.into(), &value.into());
    }
    let locales = js_sys::Array::of1(&language().into());
    js_sys::Intl::DateTimeFormat::new(&locales, &options)
        .format()
        .call1(&wasm_bindgen::JsValue::UNDEFINED, d)
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default()
}

fn number_format(value: f64, options: &[(&str, &str)]) -> String {
    let opts = js_sys::Object::new();
    for (key, v) in options {
        let _ = js_sys::Reflect::set(&opts, &(*key).into(), &(*v).into());
    }
    let locales = js_sys::Array::of1(&language().into());
    js_sys::Intl::NumberFormat::new(&locales, &opts)
        .format()
        .call1(&wasm_bindgen::JsValue::UNDEFINED, &value.into())
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| value.to_string())
}

/// A number with exactly `decimals` decimals, as the language writes it
/// (8.3 is "8,3" in Swedish). Read the language, so call it inside a closure.
pub fn format_number(value: f64, decimals: u8) -> String {
    let d = decimals.to_string();
    number_format(value, &[("minimumFractionDigits", &d), ("maximumFractionDigits", &d)])
}

/// A whole percentage (42.0 for 42 %) as the language writes it: "42%" in
/// English, "42 %" in Swedish.
pub fn format_percent(percent: f64) -> String {
    number_format(percent / 100.0, &[("style", "percent"), ("maximumFractionDigits", "0")])
}

/// The text either side of the first `code` in `text`, so a sentence with a
/// code token in it can put the token wherever its language does.
pub fn split_around<'a>(text: &'a str, code: &str) -> (&'a str, &'a str) {
    match text.split_once(code) {
        Some(parts) => parts,
        None => (text, ""),
    }
}

/// A sentence whose `code` token is shown as `<code>`.
pub fn with_code(text: String, code: &str) -> View {
    let (before, after) = split_around(&text, code);
    let (before, after) = (before.to_string(), after.to_string());
    view! { {before}<code>{code.to_string()}</code>{after} }.into_view()
}
