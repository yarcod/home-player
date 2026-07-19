use crate::config::resolve_image_url;
use crate::model::{ActionType, Item, ItemType};
use leptos::*;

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
    // Assumes a 0-100 scale (IGDB aggregated rating via game-sync). A future
    // Jellyfin rating (0-10 community rating) must not be written under this
    // same "rating" metadata key without rescaling, or this renders as e.g. "★ 8%".
    if let Some(r) = m.get("rating").and_then(|v| v.as_f64()) {
        lines.push(format!("★ {}%", r.round() as i64));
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

#[component]
pub fn DetailOverlay(
    item: Item,
    base: String,
    on_close: Callback<()>,
    on_play: Callback<()>,
) -> impl IntoView {
    let backdrop = item.image_url.as_ref().map(|u| resolve_image_url(&base, u));
    let lines = metadata_lines(&item);
    let description = item.metadata.get("description").and_then(|v| v.as_str()).map(str::to_string);
    // For games the subtitle is just the source again — show it as a badge instead.
    let source_badge = (item.item_type == ItemType::Game)
        .then(|| item.metadata.get("source").and_then(|v| v.as_str()).map(str::to_uppercase))
        .flatten();
    let subtitle = if source_badge.is_some() { None } else { item.subtitle.clone() };
    // A details-only item (e.g. a game in a browser) has nothing to play.
    let show_play = item.action.action_type != ActionType::Details;
    view! {
        <div class="overlay-scrim" data-testid="detail-overlay">
            <div class="overlay-panel">
                {backdrop.map(|s| view! { <img class="overlay-art" src=s /> })}
                <div class="overlay-body">
                    <h1 class="overlay-title">{item.title.clone()}</h1>
                    {source_badge.map(|b| view! { <span class="overlay-badge">{b}</span> })}
                    {subtitle.map(|s| view! { <p class="overlay-subtitle">{s}</p> })}
                    <ul class="overlay-meta">
                        {lines.into_iter().map(|l| view! { <li>{l}</li> }).collect_view()}
                    </ul>
                    {description.map(|d| view! { <p class="overlay-description">{d}</p> })}
                    <div class="overlay-actions">
                        {show_play.then(|| view! {
                            <button class="hero-btn primary" data-testid="overlay-play"
                                on:click=move |_| on_play.call(())>"Play"</button>
                        })}
                        <button class="hero-btn" data-testid="overlay-close"
                            on:click=move |_| on_close.call(())>"Close"</button>
                    </div>
                </div>
            </div>
        </div>
    }
}
