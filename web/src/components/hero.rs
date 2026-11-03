use crate::config::resolve_image_url;
use crate::model::{ActionType, Item};
use leptos::*;

#[component]
/// `focused_button` is the index within the hero's own action row, so Left
/// and Right move between Resume and Details rather than doing nothing.
#[allow(clippy::too_many_arguments)]
pub fn HeroBanner(
    item: Item,
    base: String,
    focused: Signal<bool>,
    focused_button: Signal<usize>,
    on_play: Callback<()>,
    on_details: Callback<()>,
    on_hover: Callback<usize>,
) -> impl IntoView {
    let backdrop = item.image_url.as_ref().map(|u| resolve_image_url(&base, u));
    let logo = item.logo_url.as_ref().map(|u| resolve_image_url(&base, u));
    let progress = item.progress;
    let resume_label = if matches!(progress, Some(p) if p > 0.0) { "Resume" } else { "Play" };
    // A details-only hero (e.g. a game in a browser) has nothing to "play" —
    // mirror the overlay's gate (see overlay.rs) and hide the button entirely.
    let show_play = item.action.action_type != ActionType::Details;
    // With no Play button, Details is the only target, so it owns index 0 as
    // well as 1 — otherwise focus would sit on a button that is not rendered.
    let play_focused = Signal::derive(move || focused.get() && focused_button.get() == 0);
    let details_focused = Signal::derive(move || {
        focused.get() && (focused_button.get() >= 1 || !show_play)
    });
    let art_failed = create_rw_signal(false);
    let logo_failed = create_rw_signal(false);
    let title = item.title.clone();
    view! {
        <header class="hero" class:focused=move || focused.get() data-testid="hero">
            {move || backdrop.clone().filter(|_| !art_failed.get()).map(|s| view! {
                <img class="hero-art" src=s on:error=move |_| art_failed.set(true) />
            })}
            <div class="hero-fade"></div>
            <div class="hero-content">
                {move || match logo.clone().filter(|_| !logo_failed.get()) {
                    Some(l) => view! {
                        <img class="hero-logo" src=l on:error=move |_| logo_failed.set(true) />
                    }.into_view(),
                    None => view! { <h1 class="hero-title">{title.clone()}</h1> }.into_view(),
                }}
                {item.subtitle.clone().map(|s| view! { <p class="hero-subtitle">{s}</p> })}
                {progress.filter(|p| *p > 0.0).map(|p| {
                    let pct = format!("{}%", (p * 100.0).round());
                    view! { <div class="hero-progress"><div class="hero-progress-fill" style=format!("width:{pct}") /></div> }
                })}
                <div class="hero-actions">
                    {show_play.then(|| view! {
                        <button class="hero-btn primary" data-testid="hero-play"
                            class:focused=move || play_focused.get()
                            on:mouseenter=move |ev: web_sys::MouseEvent| {
                                crate::scroll::note_pointer_focus(ev.client_x());
                                on_hover.call(0)
                            }
                            on:click=move |_| on_play.call(())>{resume_label}</button>
                    })}
                    <button class="hero-btn" data-testid="hero-details"
                        class:focused=move || details_focused.get()
                        on:mouseenter=move |ev: web_sys::MouseEvent| {
                            crate::scroll::note_pointer_focus(ev.client_x());
                            on_hover.call(1)
                        }
                        on:click=move |_| on_details.call(())>"Details"</button>
                </div>
            </div>
        </header>
    }
}
