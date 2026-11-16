use crate::api::{AudioTrack, SubtitleTrack};
use crate::i18n::t;
use leptos::*;

/// Human-readable option label for a subtitle track.
pub fn subtitle_label(track: &SubtitleTrack) -> String {
    track
        .title
        .clone()
        .or_else(|| track.language.clone())
        .unwrap_or_else(|| t::player_track_n(track.index))
}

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

/// The combined "Ljud & text" panel: an audio column (only when there is a
/// choice) and a subtitle column (only when there are subtitles). `active_*`
/// mark the current choice; picks report through the callbacks and the owner
/// decides what happens next (the panel itself never closes).
#[component]
pub fn TrackPanel(
    audio: Vec<AudioTrack>,
    active_audio: Option<i64>,
    subtitles: Vec<SubtitleTrack>,
    active_sub: Option<i64>,
    on_audio: Callback<i64>,
    on_sub: Callback<Option<i64>>,
) -> impl IntoView {
    let audio_column = audio_switchable(&audio).then(|| {
        view! {
            <div class="track-col track-col-audio">
                <h2 class="track-heading">{move || t::player_audio()}</h2>
                <ul class="track-list">
                    {audio.into_iter().map(|track| {
                        let idx = track.index;
                        let is_active = active_audio == Some(idx);
                        view! {
                            <li>
                                <button
                                    class="hero-btn track-option"
                                    class:active=is_active
                                    data-testid=format!("audio-option-{idx}")
                                    data-nav=format!("audio-{idx}")
                                    data-primary=is_active.then_some("")
                                    on:click=move |_| on_audio.call(idx)>
                                    {move || audio_label(&track)}
                                </button>
                            </li>
                        }
                    }).collect_view()}
                </ul>
            </div>
        }
    });
    let subs_column = (!subtitles.is_empty()).then(|| {
        view! {
            <div class="track-col track-col-subs">
                <h2 class="track-heading">{move || t::player_subtitles()}</h2>
                <ul class="track-list">
                    <li>
                        <button
                            class="hero-btn track-option"
                            class:active=active_sub.is_none()
                            data-testid="subtitle-off"
                            data-nav="sub-off"
                            data-primary=active_sub.is_none().then_some("")
                            on:click=move |_| on_sub.call(None)>
                            {move || t::player_subtitles_off()}
                        </button>
                    </li>
                    {subtitles.into_iter().map(|track| {
                        let idx = track.index;
                        let is_active = active_sub == Some(idx);
                        let is_text = track.is_text;
                        view! {
                            <li>
                                <button
                                    class="hero-btn track-option"
                                    class:active=is_active
                                    data-testid=format!("subtitle-option-{idx}")
                                    data-nav=format!("sub-{idx}")
                                    data-primary=is_active.then_some("")
                                    on:click=move |_| on_sub.call(Some(idx))>
                                    {move || subtitle_label(&track)}
                                    {(!is_text).then(|| view! {
                                        <span class="subtitle-warning">
                                            {move || t::player_burn_in_warning()}
                                        </span>
                                    })}
                                </button>
                            </li>
                        }
                    }).collect_view()}
                </ul>
            </div>
        }
    });
    view! {
        <div class="overlay-panel track-panel" data-testid="track-panel">
            {audio_column}
            {subs_column}
        </div>
    }
}
