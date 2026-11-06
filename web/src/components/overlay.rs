use crate::api;
use crate::config::resolve_image_url;
use crate::dom_nav;
use crate::hero::rating_label;
use crate::model::{ActionType, InstallJob, Item, ItemType};
use leptos::*;
use wasm_bindgen_futures::spawn_local;

/// The fixed vocabulary of GPU slice profiles offered in the picker.
pub const GPU_PROFILES: [&str; 3] = ["Q-8C", "Q-12C", "Q-24C"];

/// The overlay's root, for remote navigation.
pub const OVERLAY_SCOPE: &str = ".overlay-scrim";

fn install_state_label(state: &str) -> Option<&'static str> {
    match state {
        "installed" => Some("Installed"),
        "installing" => Some("Installing…"),
        "not_installed" => Some("Not installed"),
        "queued" => Some("Queued"),
        "update_available" => Some("Update available"),
        _ => None,
    }
}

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
    if let Some(c) = m.get("certificate").and_then(|v| v.as_str()) {
        lines.push(c.to_string());
    }
    // Every source reports 0-100, which the backend sees to.
    if let Some(r) = m.get("rating").and_then(|v| v.as_f64()) {
        lines.push(format!("★ {}", rating_label(r)));
    }
    if let Some(g) = m.get("genres").and_then(|v| v.as_array()) {
        let names: Vec<&str> = g.iter().filter_map(|v| v.as_str()).collect();
        if !names.is_empty() {
            lines.push(names.join(" · "));
        }
    }
    if let Some(s) = m.get("state").and_then(|v| v.as_str()) {
        if let Some(label) = install_state_label(s) {
            lines.push(label.to_string());
        }
    }
    if let Some(s) = m.get("status").and_then(|v| v.as_str()) {
        lines.push(s.to_string());
    }
    if let Some(a) = m.get("air_date").and_then(|v| v.as_str()) {
        lines.push(a.to_string());
    }
    lines
}

/// What an install is doing, or why it stopped: "it failed" without the reason
/// is useless when the reason is a token that needs reseeding.
pub fn install_status_text(job: &InstallJob) -> String {
    match job.state.as_str() {
        "queued" => "Queued for install".to_string(),
        "downloading" | "verifying" => match job.percent {
            Some(p) => format!("Installing — {}%", p.floor() as i64),
            None => "Installing".to_string(),
        },
        "failed" => job
            .reason
            .clone()
            .map(|r| format!("Install failed: {r}"))
            .unwrap_or_else(|| "Install failed".to_string()),
        "cancelled" => "Install cancelled".to_string(),
        "interrupted" => job
            .reason
            .clone()
            .unwrap_or_else(|| "Install interrupted".to_string()),
        other => other.to_string(),
    }
}

#[component]
pub fn DetailOverlay(
    item: Item,
    base: String,
    on_close: Callback<()>,
    on_play: Callback<()>,
    on_install: Callback<()>,
    on_cancel_install: Callback<String>,
    /// Go to the game's store page. Absent, the store is only named.
    #[prop(optional)]
    on_source: Option<Callback<String>>,
    /// Go to the series an episode belongs to. Absent, there's no way there from here.
    #[prop(optional)]
    on_series: Option<Callback<String>>,
) -> impl IntoView {
    let focus_key = item.id.clone();
    dom_nav::after_render(move || dom_nav::enter(OVERLAY_SCOPE, &focus_key));
    // A sheet is taller than wide, which suits a poster and would crop a backdrop.
    let art = item.poster_url.as_ref().or(item.image_url.as_ref()).map(|u| resolve_image_url(&base, u));
    let series_button = item.series_id().map(str::to_string).zip(on_series).map(|(id, open)| view! {
        <button class="hero-btn" data-testid="overlay-series" data-nav="series"
            on:click=move |_| open.call(id.clone())>"All episodes"</button>
    });
    let lines = metadata_lines(&item);
    // Install is an operation on the item, not a launch action — it has a
    // lifecycle rather than an outcome, and the backend performs it, so it
    // needs no client capability and no ActionType of its own.
    let installable = item.is_installable();
    let running_job = item.install_job();
    let description = item.metadata.get("description").and_then(|v| v.as_str()).map(str::to_string);
    // For games the subtitle is just the source again — show it as a badge instead.
    let source = (item.item_type == ItemType::Game)
        .then(|| item.source().map(str::to_string))
        .flatten();
    let source_badge = source.as_ref().map(|s| s.to_uppercase());
    let subtitle = if source_badge.is_some() { None } else { item.subtitle.clone() };
    // A details-only item (e.g. a game in a browser) has nothing to play.
    let show_play = item.action.action_type != ActionType::Details;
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
                            data-nav=format!("profile-{profile}")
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

    // A running install replaces the Install button with live state; a
    // terminal one explains itself, because "it failed" without the reason is
    // useless when the reason is a token that needs reseeding.
    let install_status = running_job.as_ref().map(|job| {
        let detail = install_status_text(job);
        view! { <p class="overlay-install" data-testid="overlay-install-status">{detail}</p> }
    });

    let cancel_button = running_job
        .as_ref()
        .filter(|job| job.is_running() && job.cancellable)
        .map(|job| {
            let job_id = job.job_id.clone();
            view! {
                <button class="hero-btn" data-testid="overlay-install-cancel" data-nav="cancel"
                    on:click=move |_| on_cancel_install.call(job_id.clone())>"Cancel install"</button>
            }
        });

    let art_failed = create_rw_signal(false);
    view! {
        <div class="overlay-scrim" data-testid="detail-overlay">
            <div class="overlay-panel">
                {move || art.clone().filter(|_| !art_failed.get()).map(|s| view! {
                    <img class="overlay-art" src=s on:error=move |_| art_failed.set(true) />
                })}
                <div class="overlay-body">
                    <h1 class="overlay-title">{item.title.clone()}</h1>
                    {source_badge.map(|b| match (on_source, source.clone()) {
                        (Some(open), Some(source)) => view! {
                            <button class="overlay-badge overlay-source" data-testid="overlay-source"
                                data-nav="source" title=format!("Go to {b}")
                                on:click=move |_| open.call(source.clone())>{b.clone()}</button>
                        }.into_view(),
                        _ => view! { <span class="overlay-badge">{b}</span> }.into_view(),
                    })}
                    {subtitle.map(|s| view! { <p class="overlay-subtitle">{s}</p> })}
                    <ul class="overlay-meta">
                        {lines.into_iter().map(|l| view! { <li>{l}</li> }).collect_view()}
                    </ul>
                    {description.map(|d| view! { <p class="overlay-description">{d}</p> })}
                    {install_status}
                    <div class="overlay-actions">
                        {show_play.then(|| view! {
                            <button class="hero-btn primary" data-testid="overlay-play" data-nav="play" data-primary="true"
                                on:click=move |_| on_play.call(())>"Play"</button>
                        })}
                        {installable.then(|| view! {
                            <button class="hero-btn primary" data-testid="overlay-install" data-nav="install" data-primary="true"
                                on:click=move |_| on_install.call(())>"Install"</button>
                        })}
                        {cancel_button}
                        {series_button}
                        <button class="hero-btn" data-testid="overlay-close" data-nav="close"
                            on:click=move |_| on_close.call(())>"Close"</button>
                    </div>
                    {profile_picker}
                </div>
            </div>
        </div>
    }
}
