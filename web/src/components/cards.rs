use crate::config::resolve_image_url;
use crate::model::{CardStyle, Item, ItemType};
use leptos::*;

/// Choose the image URL for a card based on its row's card style.
pub fn card_image_src(item: &Item, style: &CardStyle, base: &str) -> Option<String> {
    let raw = match style {
        CardStyle::Poster => item.poster_url.as_ref().or(item.image_url.as_ref()),
        CardStyle::Landscape | CardStyle::LandscapeInset => {
            item.image_url.as_ref().or(item.poster_url.as_ref())
        }
    }?;
    Some(resolve_image_url(base, raw))
}

fn badge_text(item: &Item) -> Option<String> {
    if item.item_type == ItemType::Upcoming {
        let status = item.metadata.get("status").and_then(|v| v.as_str());
        let air = item.metadata.get("air_date").and_then(|v| v.as_str());
        match (status, air) {
            (Some(s), _) => Some(s.to_string()),
            (None, Some(a)) => Some(a.to_string()),
            _ => None,
        }
    } else {
        None
    }
}

#[component]
pub fn LandscapeCard(item: Item, base: String, focused: bool, on_click: Callback<()>) -> impl IntoView {
    let src = card_image_src(&item, &CardStyle::Landscape, &base);
    let badge = badge_text(&item);
    let cls = if focused { "card landscape focused" } else { "card landscape" };
    view! {
        <div class=cls data-testid="card-landscape" on:click=move |_| on_click.call(())>
            {src.map(|s| view! { <img class="card-art" src=s /> })}
            {badge.map(|b| view! { <span class="badge">{b}</span> })}
            <div class="card-caption">
                <span class="card-title">{item.title.clone()}</span>
                {item.subtitle.clone().map(|s| view! { <span class="card-subtitle">{s}</span> })}
            </div>
        </div>
    }
}

#[component]
pub fn LandscapeInsetCard(item: Item, base: String, focused: bool, on_click: Callback<()>) -> impl IntoView {
    let src = card_image_src(&item, &CardStyle::LandscapeInset, &base);
    let progress = item.progress;
    let cls = if focused { "card landscape-inset focused" } else { "card landscape-inset" };
    view! {
        <div class=cls data-testid="card-landscape-inset" on:click=move |_| on_click.call(())>
            {src.map(|s| view! { <img class="card-art" src=s /> })}
            {progress.map(|p| {
                let pct = format!("{}%", (p * 100.0).round());
                view! { <div class="progress"><div class="progress-fill" style=format!("width:{pct}") /></div> }
            })}
            <div class="card-caption">
                <span class="card-title">{item.title.clone()}</span>
                {item.subtitle.clone().map(|s| view! { <span class="card-subtitle">{s}</span> })}
            </div>
        </div>
    }
}

#[component]
pub fn PosterCard(item: Item, base: String, focused: bool, on_click: Callback<()>) -> impl IntoView {
    let src = card_image_src(&item, &CardStyle::Poster, &base);
    let cls = if focused { "card poster focused" } else { "card poster" };
    view! {
        <div class=cls data-testid="card-poster" on:click=move |_| on_click.call(())>
            {src.map(|s| view! { <img class="card-art" src=s /> })}
            <span class="card-title poster-title">{item.title.clone()}</span>
        </div>
    }
}

#[component]
pub fn Card(item: Item, base: String, style: CardStyle, focused: bool, on_click: Callback<()>) -> impl IntoView {
    match style {
        CardStyle::Landscape => view! { <LandscapeCard item base focused on_click /> }.into_view(),
        CardStyle::LandscapeInset => view! { <LandscapeInsetCard item base focused on_click /> }.into_view(),
        CardStyle::Poster => view! { <PosterCard item base focused on_click /> }.into_view(),
    }
}
