use crate::config::resolve_image_url;
use crate::dom_nav;
use crate::hero::rating_label;
use crate::i18n::t;
use crate::model::{ActionType, InstallJob, Item};
use leptos::*;

/// The fixed vocabulary of GPU slice profiles offered on a game's page.
pub const GPU_PROFILES: [&str; 3] = ["Q-8C", "Q-12C", "Q-24C"];

/// The overlay's root, for remote navigation.
pub const OVERLAY_SCOPE: &str = ".overlay-scrim";

fn install_state_label(state: &str) -> Option<String> {
    match state {
        "installed" => Some(t::details_state_installed()),
        "installing" => Some(t::details_state_installing()),
        "not_installed" => Some(t::details_state_not_installed()),
        "queued" => Some(t::details_state_queued()),
        "update_available" => Some(t::details_state_update_available()),
        _ => None,
    }
}

/// Human-readable metadata lines for the detail overlay. Call it inside a
/// closure: the words follow the language.
pub fn metadata_lines(item: &Item) -> Vec<String> {
    let mut lines = Vec::new();
    let m = &item.metadata;
    if let Some(y) = m.get("year").and_then(|v| v.as_i64()) {
        lines.push(y.to_string());
    }
    if let Some(r) = m.get("runtime_minutes").and_then(|v| v.as_i64()) {
        lines.push(crate::hero::clock(r as f64));
    }
    if let Some(c) = m.get("certificate").and_then(|v| v.as_str()) {
        lines.push(c.to_string());
    }
    // Every source reports 0-100, which the backend sees to.
    if let Some(r) = m.get("rating").and_then(|v| v.as_f64()) {
        lines.push(format!("★ {}", rating_label(r)));
    }
    if let Some(g) = m.get("genres").and_then(|v| v.as_array()) {
        let names: Vec<String> = g.iter().filter_map(|v| v.as_str()).map(crate::i18n::genre).collect();
        if !names.is_empty() {
            lines.push(names.join(" · "));
        }
    }
    if let Some(s) = m.get("state").and_then(|v| v.as_str()) {
        if let Some(label) = install_state_label(s) {
            lines.push(label);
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
        "queued" => t::details_install_queued(),
        "downloading" | "verifying" => match job.percent {
            Some(p) => t::details_install_progress(crate::i18n::format_percent(p.floor())),
            None => t::details_install_installing(),
        },
        "failed" => job
            .reason
            .clone()
            .map(t::details_install_failed_reason)
            .unwrap_or_else(t::details_install_failed),
        "cancelled" => t::details_install_cancelled(),
        "interrupted" => job
            .reason
            .clone()
            .unwrap_or_else(t::details_install_interrupted),
        other => other.to_string(),
    }
}

#[component]
pub fn DetailOverlay(
    item: Item,
    base: String,
    on_close: Callback<()>,
    on_play: Callback<()>,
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
            on:click=move |_| open.call(id.clone())>{move || t::details_all_episodes()}</button>
    });
    let meta_item = item.clone();
    let description = item.metadata.get("description").and_then(|v| v.as_str()).map(str::to_string);
    let has_subtitle = item.subtitle.is_some();
    let subtitle_item = item.clone();
    let is_game = item.item_type == crate::model::ItemType::Game;
    // A details-only item has nothing to play.
    let show_play = item.action.action_type != ActionType::Details;

    let art_failed = create_rw_signal(false);
    view! {
        <div class="overlay-scrim" data-testid="detail-overlay">
            <div class="overlay-panel">
                {move || art.clone().filter(|_| !art_failed.get()).map(|s| view! {
                    <img class="overlay-art" src=s on:error=move |_| art_failed.set(true) />
                })}
                <div class="overlay-body">
                    <h1 class="overlay-title">{item.title.clone()}</h1>
                    {has_subtitle.then(|| view! { <p class="overlay-subtitle">{move || super::cards::subtitle_line(&subtitle_item)}</p> })}
                    <ul class="overlay-meta">
                        {move || metadata_lines(&meta_item).into_iter().map(|l| view! { <li>{l}</li> }).collect_view()}
                    </ul>
                    {description.map(|d| view! { <p class="overlay-description">{d}</p> })}
                    <div class="overlay-actions">
                        {show_play.then(|| view! {
                            <button class="hero-btn primary" data-testid="overlay-play" data-nav="play" data-primary="true"
                                on:click=move |_| on_play.call(())>{move || if is_game { t::details_play_game() } else { t::details_play() }}</button>
                        })}
                        {series_button}
                        <button class="hero-btn" data-testid="overlay-close" data-nav="close"
                            on:click=move |_| on_close.call(())>{move || t::details_close()}</button>
                    </div>
                </div>
            </div>
        </div>
    }
}
