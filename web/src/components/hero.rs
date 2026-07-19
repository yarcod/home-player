use crate::config::resolve_image_url;
use crate::model::{ActionType, Item};
use leptos::*;

#[component]
pub fn HeroBanner(item: Item, base: String, focused: bool, on_play: Callback<()>, on_details: Callback<()>) -> impl IntoView {
    let backdrop = item.image_url.as_ref().map(|u| resolve_image_url(&base, u));
    let logo = item.logo_url.as_ref().map(|u| resolve_image_url(&base, u));
    let progress = item.progress;
    let resume_label = if matches!(progress, Some(p) if p > 0.0) { "Resume" } else { "Play" };
    let cls = if focused { "hero focused" } else { "hero" };
    // A details-only hero (e.g. a game in a browser) has nothing to "play" —
    // mirror the overlay's gate (see overlay.rs) and hide the button entirely.
    let show_play = item.action.action_type != ActionType::Details;
    view! {
        <header class=cls data-testid="hero">
            {backdrop.map(|s| view! { <img class="hero-art" src=s /> })}
            <div class="hero-fade"></div>
            <div class="hero-content">
                {match logo {
                    Some(l) => view! { <img class="hero-logo" src=l /> }.into_view(),
                    None => view! { <h1 class="hero-title">{item.title.clone()}</h1> }.into_view(),
                }}
                {item.subtitle.clone().map(|s| view! { <p class="hero-subtitle">{s}</p> })}
                {progress.filter(|p| *p > 0.0).map(|p| {
                    let pct = format!("{}%", (p * 100.0).round());
                    view! { <div class="hero-progress"><div class="hero-progress-fill" style=format!("width:{pct}") /></div> }
                })}
                <div class="hero-actions">
                    {show_play.then(|| view! {
                        <button class="hero-btn primary" data-testid="hero-play"
                            on:click=move |_| on_play.call(())>{resume_label}</button>
                    })}
                    <button class="hero-btn" data-testid="hero-details"
                        on:click=move |_| on_details.call(())>"Details"</button>
                </div>
            </div>
        </header>
    }
}
