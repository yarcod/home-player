use crate::config::resolve_image_url;
use crate::model::Item;
use leptos::*;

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
