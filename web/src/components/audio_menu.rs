use crate::api::AudioTrack;
use crate::i18n::t;
use leptos::*;

/// Human-readable option label for an audio track.
pub fn audio_label(track: &AudioTrack) -> String {
    track
        .title
        .clone()
        .or_else(|| track.language.clone())
        .unwrap_or_else(|| t::player_track_n(track.index))
}

/// True when there is an alternative audio track to switch to — a single
/// track (or none) leaves nothing to pick.
pub fn audio_switchable(tracks: &[AudioTrack]) -> bool {
    tracks.len() > 1
}

/// Audio track picker shown over the player. `active` is the currently
/// playing stream index; there is no "off" — selecting reports the chosen
/// index through `on_select` and the parent re-negotiates the session.
#[component]
pub fn AudioMenu(
    tracks: Vec<AudioTrack>,
    active: Option<i64>,
    on_select: Callback<i64>,
    on_close: Callback<()>,
) -> impl IntoView {
    view! {
        <div class="overlay-scrim audio-menu" data-testid="audio-menu">
            <div class="overlay-panel audio-panel">
                <div class="overlay-body">
                    <h1 class="overlay-title">{move || t::player_audio()}</h1>
                    <ul class="audio-options">
                        {tracks.into_iter().map(|track| {
                            let idx = track.index;
                            let label_track = track.clone();
                            let is_active = active == Some(idx);
                            view! {
                                <li>
                                    <button
                                        class="hero-btn audio-option"
                                        class:active=is_active
                                        data-testid=format!("audio-option-{idx}")
                                        data-nav=format!("audio-{idx}")
                                        data-primary=is_active.then_some("")
                                        on:click=move |_| on_select.call(idx)>
                                        {move || audio_label(&label_track)}
                                    </button>
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                    <div class="overlay-actions">
                        <button class="hero-btn" data-testid="audio-menu-close" data-nav="audio-close"
                            on:click=move |_| on_close.call(())>{move || t::player_close()}</button>
                    </div>
                </div>
            </div>
        </div>
    }
}
