//! The player's one piece of chrome: a frosted capsule along the bottom with
//! play/pause, the times either side of a thin progress bar, the title with the
//! time the film ends, and the "Ljud & text" pill. It only shows state;
//! PlayerView owns the video and decides what each callback does.

use crate::i18n::t;
use crate::player_fmt::{ends_at, format_clock, format_remaining, now_minutes_of_day};
use leptos::*;
use wasm_bindgen::JsCast;

/// A pointer click (detail > 0; the remote's `click()` has 0) must not leave
/// focus on the button, or the next Left/Right would walk the capsule instead
/// of seeking.
fn drop_pointer_focus(ev: &ev::MouseEvent) {
    if ev.detail() > 0 {
        if let Some(el) = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .and_then(|el| el.closest("button").ok().flatten())
            .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = el.blur();
        }
    }
}

/// How far along `at` is in a film of `duration`, 0–1; 0 while the length is unknown.
pub fn fraction(at: f64, duration: f64) -> f64 {
    if !at.is_finite() || !duration.is_finite() || duration <= 0.0 {
        return 0.0;
    }
    (at / duration).clamp(0.0, 1.0)
}

#[component]
pub fn PlayerCapsule(
    title: Signal<Option<String>>,
    subtitle: Signal<Option<String>>,
    position: Signal<f64>,
    duration: Signal<f64>,
    buffered: Signal<f64>,
    paused: Signal<bool>,
    show_tracks: Signal<bool>,
    on_toggle: Callback<()>,
    on_seek_to: Callback<f64>,
    on_tracks: Callback<()>,
    on_hover: Callback<bool>,
    /// Minutes since local midnight, refreshed by the owner while the capsule
    /// shows so "slutar" moves with the clock when paused. Without it the end
    /// time is computed from the clock whenever the position changes.
    #[prop(optional)]
    clock: Option<Signal<f64>>,
    /// The slim seek strip: a seek from a clean screen shows only the bar and
    /// the times, more see-through (styled by `capsule-strip`).
    #[prop(optional, into)]
    strip: Signal<bool>,
    /// The change a run of seeks has made ("+30 s"), shown over the head.
    #[prop(optional, into)]
    seek_label: Signal<Option<String>>,
    /// The strip is showing (`capsule-strip-shown`); `strip` alone is its slim
    /// layout, which lasts through the fade-out.
    #[prop(optional, into)]
    strip_shown: Signal<bool>,
) -> impl IntoView {
    let played = move || format!("{:.3}%", fraction(position.get(), duration.get()) * 100.0);
    let loaded = move || format!("{:.3}%", fraction(buffered.get(), duration.get()) * 100.0);
    let ends = move || {
        let now = clock.map(|c| c.get()).unwrap_or_else(now_minutes_of_day);
        let (at, length) = (position.get(), duration.get());
        format_remaining(at, length)
            .and_then(|_| ends_at(now, (length - at).max(0.0)))
            .map(|time| t::player_ends_at(time))
            .unwrap_or_default()
    };
    // Click only; the air mouse makes dragging a poor fit for a TV. Measured
    // on the bar itself: Leptos delegates clicks, so the event's target may be
    // the fill or the head and its current target the document.
    let bar_ref: NodeRef<html::Div> = create_node_ref();
    let on_bar_click = move |ev: ev::MouseEvent| {
        let Some(bar) = bar_ref.get_untracked() else {
            return;
        };
        // The bar takes focus from the remote; a pointer must not leave it there.
        if ev.detail() > 0 {
            let _ = bar.blur();
        }
        let rect = bar.get_bounding_client_rect();
        let length = duration.get_untracked();
        if rect.width() > 0.0 && length.is_finite() && length > 0.0 {
            let at = ((ev.client_x() as f64 - rect.left()) / rect.width()).clamp(0.0, 1.0);
            on_seek_to.call(at * length);
        }
    };
    view! {
        <div class="player-capsule" class:capsule-strip=move || strip.get()
            class:capsule-strip-shown=move || strip_shown.get() data-testid="player-capsule"
            on:mouseenter=move |_| on_hover.call(true)
            on:mouseleave=move |_| on_hover.call(false)>
            <button class="capsule-play" data-nav="play" data-primary=""
                aria-label=move || if paused.get() { t::player_play() } else { t::player_pause() }
                on:click=move |ev| {
                    drop_pointer_focus(&ev);
                    on_toggle.call(())
                }>
                {move || if paused.get() {
                    view! {
                        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                            <path d="M8 5.5v13a1 1 0 0 0 1.5.86l10.4-6.5a1 1 0 0 0 0-1.72L9.5 4.64A1 1 0 0 0 8 5.5z"/>
                        </svg>
                    }
                } else {
                    view! {
                        <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                            <rect x="6" y="5" width="4" height="14" rx="1"/>
                            <rect x="14" y="5" width="4" height="14" rx="1"/>
                        </svg>
                    }
                }}
            </button>
            <span class="capsule-time capsule-elapsed">
                {move || format_clock(position.get()).unwrap_or_default()}
            </span>
            <div class="capsule-mid">
                <div class="capsule-row">
                    {move || title.get().map(|name| view! {
                        <span class="capsule-name">
                            <span class="capsule-title">{name}</span>
                            {move || subtitle.get().map(|s| view! {
                                <span class="capsule-subtitle">{s}</span>
                            })}
                        </span>
                    })}
                    <span class="capsule-ends">{ends}</span>
                </div>
                // Focusable for the remote (Down from the buttons), but no
                // data-nav: stepping between the buttons passes over it.
                <div class="capsule-bar" tabindex="-1" data-testid="capsule-bar"
                    node_ref=bar_ref on:click=on_bar_click>
                    <div class="capsule-buffered" style:width=loaded></div>
                    <div class="capsule-fill" style:width=played></div>
                    <div class="capsule-head" style:left=played></div>
                    {move || seek_label.get().map(|label| view! {
                        <span class="capsule-delta" data-testid="capsule-delta" style:left=played>{label}</span>
                    })}
                </div>
            </div>
            <span class="capsule-time capsule-remaining">
                {move || format_remaining(position.get(), duration.get()).unwrap_or_default()}
            </span>
            {move || show_tracks.get().then(|| view! {
                <button class="capsule-tracks" data-nav="tracks" data-testid="player-tracks"
                    on:click=move |ev| {
                        drop_pointer_focus(&ev);
                        on_tracks.call(())
                    }>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                        <rect x="3" y="6" width="18" height="12" rx="2"/>
                        <path d="M7 12h4M13 12h4M7 15h7"/>
                    </svg>
                    {move || t::player_tracks()}
                </button>
            })}
        </div>
    }
}
