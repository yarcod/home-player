//! The settings screen: what the app is set to, and the language to show it in.

use crate::api;
use crate::i18n::{self, t};
use leptos::*;
use std::cell::Cell;

/// Where the remote moves while Settings is up.
pub const SCOPE: &str = ".settings-screen";

thread_local! {
    static LIST_OPEN: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
}

/// Whether the language list is open, and so takes Back before the screen does.
pub fn list_is_open() -> bool {
    LIST_OPEN.get().is_some_and(|o| o.try_get_untracked().unwrap_or(false))
}

/// Shut the language list, leaving focus on the Language row.
pub fn close_list() {
    if let Some(open) = LIST_OPEN.get() {
        open.try_set(false);
        crate::dom_nav::enter(SCOPE, "language");
    }
}

fn self_name(tag: &str) -> &'static str {
    i18n::LANGUAGES.iter().find(|(t, _)| *t == tag).map(|(_, name)| *name).unwrap_or("")
}

#[component]
pub fn SettingsScreen(
    /// The backend this client talks to.
    base: String,
) -> impl IntoView {
    let open = create_rw_signal(false);
    LIST_OPEN.set(Some(open));
    on_cleanup(move || LIST_OPEN.set(None));

    let backend = base.clone();
    let choose = move |tag: &'static str| {
        // At once, and for good on this device; the backend then tells the rest.
        i18n::set_language(tag);
        open.set(false);
        crate::dom_nav::after_render(|| crate::dom_nav::enter(SCOPE, "language"));
        let base = backend.clone();
        spawn_local(async move {
            if let Err(e) = api::put_language(&base, tag).await {
                web_sys::console::warn_1(&format!("could not save the language: {e}").into());
            }
        });
    };

    view! {
        <section class="settings-screen" data-testid="settings">
            <h1 class="browse-title">{move || t::settings_title()}</h1>
            <dl class="settings-list">
                <div class="settings-row">
                    <dt>{move || t::settings_language()}</dt>
                    <dd>
                        <button class="settings-choice" data-nav="language" data-testid="language-button"
                                aria-haspopup="menu" aria-expanded=move || open.get().to_string()
                                on:click=move |_| open.update(|o| *o = !*o)>
                            {move || self_name(&i18n::language())}
                        </button>
                        {move || open.get().then(|| {
                            let choose = choose.clone();
                            view! {
                                <div class="settings-languages" role="menu" data-testid="language-list"
                                     aria-label=move || t::settings_language_list()>
                                    {i18n::LANGUAGES.iter().map(|(tag, name)| {
                                        let tag: &'static str = tag;
                                        let choose = choose.clone();
                                        view! {
                                            <button class="settings-choice" role="menuitemradio"
                                                    data-nav=format!("language-{tag}") lang=tag
                                                    aria-checked=move || (i18n::language() == tag).to_string()
                                                    class:active=move || i18n::language() == tag
                                                    on:click=move |_| choose(tag)>
                                                {*name}
                                            </button>
                                        }
                                    }).collect_view()}
                                </div>
                            }
                        })}
                        <small>{move || t::settings_language_note()}</small>
                    </dd>
                </div>
                <div class="settings-row">
                    <dt>{move || t::settings_server()}</dt>
                    <dd>{base}</dd>
                </div>
                <div class="settings-row">
                    <dt>{move || t::settings_version()}</dt>
                    <dd>{env!("CARGO_PKG_VERSION")}</dd>
                </div>
            </dl>
        </section>
    }
}
