//! The Home Assistant screen: the entities the backend is set to show, as tiles
//! the remote can walk and switch.

use crate::api::{self, HaEntity, HaStatus};
use crate::dom_nav;
use crate::i18n::t;
use leptos::*;
use wasm_bindgen_futures::spawn_local;

/// The screen's root, for remote navigation.
pub const HA_SCOPE: &str = ".ha-grid";
/// Tiles per row. Fixed, so Up and Down can move by a row.
pub const HA_COLUMNS: usize = 4;
/// How often an open screen re-reads states, so a light switched from a phone
/// shows here too.
const REFRESH_MS: u64 = 5_000;

/// The line under a tile's name.
pub fn state_label(e: &HaEntity) -> String {
    match (e.domain.as_str(), e.on) {
        ("scene" | "script" | "button" | "input_button", _) => t::home_ha_run(),
        ("light", Some(true)) => match e.brightness {
            Some(b) => t::home_ha_on_brightness(b),
            None => t::home_ha_on(),
        },
        ("lock", Some(on)) => if on { t::home_ha_unlocked() } else { t::home_ha_locked() },
        ("cover", Some(on)) => if on { t::home_ha_open() } else { t::home_ha_closed() },
        ("media_player", _) => capitalise(&e.state),
        (_, Some(true)) => t::home_ha_on(),
        (_, Some(false)) => t::home_ha_off(),
        (_, None) => match &e.unit {
            Some(unit) => format!("{} {unit}", e.state),
            None => capitalise(&e.state.replace('_', " ")),
        },
    }
}

fn capitalise(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Swap in an entity's fresh state.
pub fn replace_entity(list: &mut [HaEntity], fresh: HaEntity) {
    if let Some(slot) = list.iter_mut().find(|e| e.entity_id == fresh.entity_id) {
        *slot = fresh;
    }
}

#[derive(Clone, PartialEq)]
enum Load {
    Loading,
    Ready(HaStatus),
    Failed,
}

#[component]
pub fn HomeAssistantScreen(base: String) -> impl IntoView {
    let load = create_rw_signal(Load::Loading);
    let alive = store_value(true);
    on_cleanup(move || alive.set_value(false));

    let fetch = {
        let base = base.clone();
        move || {
            let base = base.clone();
            spawn_local(async move {
                let next = match api::fetch_home_assistant(&base).await {
                    Ok(status) => Load::Ready(status),
                    Err(e) => {
                        leptos::logging::warn!("home assistant: {e}");
                        Load::Failed
                    }
                };
                if alive.get_value() {
                    let first = load.get_untracked() == Load::Loading;
                    load.set(next);
                    if first {
                        dom_nav::after_render(|| dom_nav::enter(HA_SCOPE, "home-assistant"));
                    }
                }
            });
        }
    };
    fetch();
    {
        let fetch = fetch.clone();
        let handle = set_interval_with_handle(
            move || {
                if alive.get_value() {
                    fetch()
                }
            },
            std::time::Duration::from_millis(REFRESH_MS),
        );
        if let Ok(handle) = handle {
            on_cleanup(move || handle.clear());
        }
    }

    let activate = move |entity_id: String| {
        let base = base.clone();
        spawn_local(async move {
            match api::activate_entity(&base, &entity_id).await {
                Ok(fresh) => load.update(|l| {
                    if let Load::Ready(status) = l {
                        replace_entity(&mut status.entities, fresh);
                    }
                }),
                Err(e) => leptos::logging::warn!("home assistant: {e}"),
            }
        });
    };

    view! {
        <section class="ha-screen" data-testid="home-assistant">
            <h1 class="browse-title">{move || t::home_ha_title()}</h1>
            {move || match load.get() {
                Load::Loading => view! { <p class="ha-note">{move || t::home_ha_loading()}</p> }.into_view(),
                Load::Failed => view! {
                    <p class="ha-note">{move || t::home_ha_failed()}</p>
                }.into_view(),
                Load::Ready(status) if !status.configured => view! {
                    <p class="ha-note">{move || t::home_ha_unconfigured_before()}" "<code>"home_assistant"</code>" "
                        {move || t::home_ha_unconfigured_after()}</p>
                }.into_view(),
                Load::Ready(status) if status.entities.is_empty() => view! {
                    <p class="ha-note">{move || t::home_ha_empty_before()}" "
                        <code>"home_player"</code>" "{move || t::home_ha_empty_after()}</p>
                }.into_view(),
                Load::Ready(status) => {
                    let activate = activate.clone();
                    view! {
                        <div class="ha-grid">
                            {status.entities.into_iter().map(|e| {
                                let id = e.entity_id.clone();
                                let activate = activate.clone();
                                let state_of = e.clone();
                                view! {
                                    <button class="ha-tile" data-nav=e.entity_id.clone()
                                            data-testid=format!("ha-{}", e.entity_id)
                                            class:on=e.on == Some(true)
                                            disabled=!e.actionable
                                            on:click=move |_| activate(id.clone())>
                                        <span class="ha-name">{e.name.clone()}</span>
                                        <span class="ha-state">{move || state_label(&state_of)}</span>
                                    </button>
                                }
                            }).collect_view()}
                        </div>
                    }.into_view()
                }
            }}
        </section>
    }
}
