use crate::api;
use crate::config::resolve_image_url;
use crate::model::{Item, ItemType};
use leptos::*;
use wasm_bindgen_futures::spawn_local;

/// The fixed vocabulary of GPU slice profiles offered in the picker.
const GPU_PROFILES: [&str; 3] = ["Q-8C", "Q-12C", "Q-24C"];

/// Human-readable metadata lines for the detail overlay.
pub fn metadata_lines(item: &Item) -> Vec<String> {
    let mut lines = Vec::new();
    let m = &item.metadata;
    if let Some(y) = m.get("year").and_then(|v| v.as_i64()) {
        lines.push(y.to_string());
    }
    if let Some(r) = m.get("runtime_minutes").and_then(|v| v.as_i64()) {
        lines.push(format!("{r} min"));
    }
    if let Some(s) = m.get("status").and_then(|v| v.as_str()) {
        lines.push(s.to_string());
    }
    if let Some(a) = m.get("air_date").and_then(|v| v.as_str()) {
        lines.push(a.to_string());
    }
    lines
}

#[component]
pub fn DetailOverlay(
    item: Item,
    base: String,
    on_close: Callback<()>,
    on_play: Callback<()>,
) -> impl IntoView {
    let backdrop = item.image_url.as_ref().map(|u| resolve_image_url(&base, u));
    let lines = metadata_lines(&item);
    let is_game = item.item_type == ItemType::Game;

    // Recommended profile comes from the item's own metadata (no fetch needed).
    let recommended = item
        .metadata
        .get("gpu_profile")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Stored override, fetched fresh for this item every time the overlay opens.
    let selected: RwSignal<Option<String>> = create_rw_signal(None);
    if is_game {
        let base_for_fetch = base.clone();
        let item_id_for_fetch = item.id.clone();
        spawn_local(async move {
            match api::get_gpu_profile(&base_for_fetch, &item_id_for_fetch).await {
                Ok(profile) => selected.set(profile),
                Err(e) => leptos::logging::error!("get_gpu_profile failed: {e}"),
            }
        });
    }

    let profile_picker = is_game.then(|| {
        let base = base.clone();
        let item_id = item.id.clone();
        view! {
            <div class="gpu-profile-picker">
                {GPU_PROFILES.iter().map(|p| {
                    let profile = p.to_string();
                    let is_recommended = recommended.as_deref() == Some(*p);
                    let base = base.clone();
                    let item_id = item_id.clone();
                    let profile_for_click = profile.clone();
                    let profile_for_class = profile.clone();
                    view! {
                        <button
                            class="gpu-profile-btn"
                            class:recommended=is_recommended
                            class:selected=move || selected.get().as_deref() == Some(profile_for_class.as_str())
                            on:click=move |_| {
                                selected.set(Some(profile_for_click.clone()));
                                let base = base.clone();
                                let item_id = item_id.clone();
                                let profile = profile_for_click.clone();
                                spawn_local(async move {
                                    if let Err(e) = api::put_gpu_profile(&base, &item_id, &profile).await {
                                        leptos::logging::error!("put_gpu_profile failed: {e}");
                                    }
                                });
                            }>
                            {profile}
                        </button>
                    }
                }).collect_view()}
            </div>
        }
    });

    view! {
        <div class="overlay-scrim" data-testid="detail-overlay">
            <div class="overlay-panel">
                {backdrop.map(|s| view! { <img class="overlay-art" src=s /> })}
                <div class="overlay-body">
                    <h1 class="overlay-title">{item.title.clone()}</h1>
                    {item.subtitle.clone().map(|s| view! { <p class="overlay-subtitle">{s}</p> })}
                    <ul class="overlay-meta">
                        {lines.into_iter().map(|l| view! { <li>{l}</li> }).collect_view()}
                    </ul>
                    {profile_picker}
                    <div class="overlay-actions">
                        <button class="hero-btn primary" data-testid="overlay-play"
                            on:click=move |_| on_play.call(())>"Play"</button>
                        <button class="hero-btn" data-testid="overlay-close"
                            on:click=move |_| on_close.call(())>"Close"</button>
                    </div>
                </div>
            </div>
        </div>
    }
}
