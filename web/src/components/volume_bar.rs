//! The receiver's volume, shown for a moment after each volume press. The
//! remote's volume keys step the Marantz itself, which has no screen the
//! couch can see, so this is the only sign a press did anything. It is
//! mounted beside the homescreen and in the overlay window, which the shell
//! brings up (without focus) over a game or app for it.

use crate::bridge;
use crate::components::system_overlay::is_overlay_view;
use crate::config::backend_base_url;
use crate::i18n::t;
use crate::live::spawn_receiver_volume;
use crate::model::ReceiverVolume;
use leptos::leptos_dom::helpers::{set_timeout_with_handle, TimeoutHandle};
use leptos::*;
use std::time::Duration;

/// How long the bar stays after the last change.
pub const VOLUME_SHOWN_MS: u64 = 2_500;
/// The top of the receiver's absolute scale.
const MARANTZ_MAX: f64 = 98.0;

/// The level as the Marantz front panel shows it on its absolute scale:
/// 0-98 in half steps, "45" or "45.5".
pub fn marantz_display(level: f64) -> String {
    let halves = (level * 200.0).round() as i64;
    if halves % 2 == 0 {
        format!("{}", halves / 2)
    } else {
        format!("{}.5", halves / 2)
    }
}

/// How full the bar is: empty at 0, full at the receiver's maximum.
pub fn bar_fraction(level: f64) -> f64 {
    (level * 100.0 / MARANTZ_MAX).clamp(0.0, 1.0)
}

#[component]
pub fn VolumeBar(volume: RwSignal<Option<ReceiverVolume>>) -> impl IntoView {
    let shown = create_rw_signal(false);
    let hide = store_value(None::<TimeoutHandle>);
    create_effect(move |_| {
        if volume.get().is_none() {
            return;
        }
        shown.set(true);
        if let Some(old) = hide.get_value() {
            old.clear();
        }
        hide.set_value(
            set_timeout_with_handle(move || shown.set(false), Duration::from_millis(VOLUME_SHOWN_MS)).ok(),
        );
    });
    on_cleanup(move || {
        if let Some(h) = hide.get_value() {
            h.clear();
        }
    });

    let level = move || volume.get().map(|v| v.level).unwrap_or(0.0);
    let muted = move || volume.get().is_some_and(|v| v.muted);
    let at_limit = move || volume.get().is_some_and(|v| v.at_limit);
    let limit = move || volume.get().and_then(|v| v.limit);
    view! {
        <div class="volume-bar" class:shown=move || shown.get() class:muted=muted
             class:at-limit=at_limit data-testid="volume-bar" aria-hidden="true">
            <svg class="volume-icon" viewBox="0 0 24 24" fill="currentColor">
                <path d="M4 9v6h4l5 4V5L8 9H4z"/>
                {move || if muted() {
                    view! { <path d="M16 9l5 6M21 9l-5 6" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round"/> }.into_view()
                } else {
                    view! { <path d="M16 8.5a4.5 4.5 0 0 1 0 7M18.5 6a8 8 0 0 1 0 12" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round"/> }.into_view()
                }}
            </svg>
            <div class="volume-track">
                <div class="volume-fill" style:width=move || format!("{:.1}%", bar_fraction(level()) * 100.0)></div>
                {move || limit().map(|l| view! {
                    <div class="volume-limit-mark" data-testid="volume-limit-mark"
                         style:left=format!("{:.1}%", bar_fraction(l) * 100.0)></div>
                })}
            </div>
            <span class="volume-number" data-testid="volume-number">
                {move || if muted() { t::home_muted() } else { marantz_display(level()) }}
            </span>
        </div>
    }
}

/// The bar, fed from the backend's `/ws`. Mounted once per window. The
/// overlay window's copy is also the one that asks the shell to bring up the
/// "louder than the safe limit?" prompt, so it is asked once, over anything.
#[component]
pub fn LiveVolumeBar() -> impl IntoView {
    let volume = create_rw_signal(None::<ReceiverVolume>);
    let asks = is_overlay_view();
    spawn_receiver_volume(backend_base_url(), move |v| {
        if asks && v.at_limit {
            spawn_local(async {
                if let Err(e) = bridge::ask_volume_limit().await {
                    leptos::logging::warn!("ask volume limit: {e}");
                }
            });
        }
        volume.set(Some(v));
    });
    view! { <VolumeBar volume=volume /> }
}
