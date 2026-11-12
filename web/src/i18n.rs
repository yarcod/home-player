//! Translations: Fluent files from `locales/` compiled in by `build.rs`.
//! `t::*` functions (generated) look up the current language, then English.
use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use leptos::*;
use std::cell::RefCell;
use std::collections::HashMap;

include!(concat!(env!("OUT_DIR"), "/i18n_generated.rs"));

pub const DEFAULT: &str = "sv";
const FALLBACK: &str = "en";

thread_local! {
    static LANGUAGE: RwSignal<String> = create_rw_signal(DEFAULT.to_string());
    static BUNDLES: RefCell<HashMap<String, FluentBundle<FluentResource>>> =
        RefCell::new(HashMap::new());
}

/// The current language tag. Tracked when read inside a reactive closure.
pub fn language() -> String {
    LANGUAGE.with(|l| l.get())
}

/// Switch language. False, and no change, for a tag we have no files for.
pub fn set_language(tag: &str) -> bool {
    if !LANGUAGES.iter().any(|(t, _)| *t == tag) {
        return false;
    }
    LANGUAGE.with(|l| l.set(tag.to_string()));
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
