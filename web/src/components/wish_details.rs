//! A title that could be wished for, opened from search's "Kan önskas": its
//! art, year and overview from Seerr, and one button, **Önska**.
//!
//! Wishing files a request that an adult still approves on their phone, so
//! the view says so. Once wished, or for a title already somewhere along the
//! way, the button gives way to a badge with the wish's state.

use crate::api;
use crate::config::resolve_image_url;
use crate::i18n::t;
use crate::model::Item;
use crate::nav::Direction;
use leptos::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

pub const SCOPE: &str = ".wish-details";
const BUTTON: &str = ".wish-details .wish-button";

/// What `POST /wishes` needs for an item: its media type, from the id's
/// prefix, and its TMDB id. None for anything that isn't a wish.
pub fn wish_target(item: &Item) -> Option<(&'static str, i64)> {
    let (kind, id) = item.id.strip_prefix("wish:")?.split_once(':')?;
    let media = match kind {
        "movie" => "movie",
        "tv" => "tv",
        _ => return None,
    };
    let tmdb = item.metadata.get("tmdb_id").and_then(|v| v.as_i64()).or_else(|| id.parse().ok())?;
    Some((media, tmdb))
}

fn wish_state(item: &Item) -> String {
    item.metadata.get("wish_state").and_then(|v| v.as_str()).unwrap_or("wishable").to_string()
}

fn year(item: &Item) -> Option<String> {
    match item.metadata.get("year")? {
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn button() -> Option<HtmlElement> {
    gloo_utils::document().query_selector(BUTTON).ok().flatten().and_then(|e| e.dyn_into().ok())
}

/// A remote key while a wish's details are up. False when none are.
///
/// Select presses Önska (a disabled button ignores it, so a second press
/// while the first wish is on its way sends nothing). Back is the opener's to
/// handle: it knows where focus goes afterwards.
pub fn press(dir: Direction) -> bool {
    if gloo_utils::document().query_selector(SCOPE).ok().flatten().is_none() {
        return false;
    }
    match (dir, button()) {
        (Direction::Select, Some(b)) => b.click(),
        // The one control there is keeps focus.
        (_, Some(b)) => crate::dom_nav::focus(&b),
        _ => {}
    }
    true
}

#[component]
pub fn WishDetails(base: String, item: Item, on_wished: Callback<()>) -> impl IntoView {
    let state = create_rw_signal(wish_state(&item));
    let sending = create_rw_signal(false);
    let failed = create_rw_signal(false);
    let target = wish_target(&item);
    let base = store_value(base);

    let send = move |_| {
        if sending.get_untracked() || state.get_untracked() != "wishable" {
            return;
        }
        let Some((media, tmdb)) = target else {
            failed.set(true);
            return;
        };
        sending.set(true);
        failed.set(false);
        let base = base.get_value();
        spawn_local(async move {
            let result = api::post_wish(&base, media, tmdb).await;
            sending.try_set(false);
            match result {
                // Only while the view is still up: its opener goes with it.
                Ok(_) => {
                    if state.try_set("requested".to_string()).is_none() {
                        on_wished.call(());
                    }
                }
                Err(e) => {
                    leptos::logging::warn!("wish failed: {e}");
                    failed.try_set(true);
                }
            }
        });
    };

    let art = item
        .image_url
        .as_ref()
        .or(item.poster_url.as_ref())
        .map(|u| resolve_image_url(&base.get_value(), u));
    let overview = item.metadata.get("overview").and_then(|v| v.as_str()).map(String::from);
    let button_ref = create_node_ref::<html::Button>();
    button_ref.on_load(|_| {
        crate::dom_nav::after_render(|| {
            if let Some(b) = button() {
                crate::dom_nav::focus(&b);
            }
        })
    });

    view! {
        <div class="wish-details" data-testid="wish-details">
            {art.map(|src| view! { <img class="wish-backdrop" src=src alt="" /> })}
            <div class="wish-body">
                <h1 class="wish-title">{item.title.clone()}</h1>
                {year(&item).map(|y| view! { <p class="wish-year">{y}</p> })}
                {overview.map(|o| view! { <p class="wish-overview">{o}</p> })}
                <div class="wish-actions">
                    {move || match state.get().as_str() {
                        "wishable" => view! {
                            <button class="hero-btn primary wish-button" data-testid="wish-button"
                                node_ref=button_ref
                                disabled=move || sending.get()
                                on:click=send>
                                {move || t::wish_button()}
                            </button>
                        }.into_view(),
                        other => crate::components::cards::wish_badge(other).map(|b| view! {
                            <span class="wish-badge" data-testid="wish-badge">{b}</span>
                        }).into_view(),
                    }}
                </div>
                {move || failed.get().then(|| view! {
                    <p class="wish-failed" data-testid="wish-failed" aria-live="polite">{move || t::wish_failed()}</p>
                })}
                {move || matches!(state.get().as_str(), "wishable" | "requested").then(|| view! {
                    <p class="wish-hint">{move || t::wish_hint()}</p>
                })}
            </div>
        </div>
    }
}
