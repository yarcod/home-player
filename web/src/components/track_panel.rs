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
///
/// Everything is a signal: the panel is built once per opening and only the
/// active markers change, so the pills keep their DOM nodes (and focus) when a
/// pick restarts the session and the track lists are renegotiated.
#[component]
pub fn TrackPanel(
    audio: Signal<Vec<AudioTrack>>,
    active_audio: Signal<Option<i64>>,
    subtitles: Signal<Vec<SubtitleTrack>>,
    active_sub: Signal<Option<i64>>,
    on_audio: Callback<i64>,
    on_sub: Callback<Option<i64>>,
) -> impl IntoView {
    // Columns appear and disappear on these, not on every list refresh.
    let show_audio = create_memo(move |_| audio_switchable(&audio.get()));
    let show_subs = create_memo(move |_| !subtitles.get().is_empty());
    let primary = |on: bool| on.then_some("");
    view! {
        <div class="overlay-panel track-panel" data-testid="track-panel">
            {move || show_audio.get().then(|| view! {
                <div class="track-col track-col-audio">
                    <h2 class="track-heading">{move || t::player_audio()}</h2>
                    <ul class="track-list">
                        <For each=move || audio.get() key=|track| track.index
                            children=move |track| {
                                let idx = track.index;
                                view! {
                                    <li>
                                        <button
                                            class="hero-btn track-option"
                                            class:active=move || active_audio.get() == Some(idx)
                                            data-testid=format!("audio-option-{idx}")
                                            data-nav=format!("audio-{idx}")
                                            data-primary=move || primary(active_audio.get() == Some(idx))
                                            on:click=move |_| on_audio.call(idx)>
                                        <span class="track-check" aria-hidden="true">
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>
                            </span>
                                            {move || audio_label(&track)}
                                        </button>
                                    </li>
                                }
                            } />
                    </ul>
                </div>
            })}
            {move || show_subs.get().then(|| view! {
                <div class="track-col track-col-subs">
                    <h2 class="track-heading">{move || t::player_subtitles()}</h2>
                    <ul class="track-list">
                        <li>
                            <button
                                class="hero-btn track-option"
                                class:active=move || active_sub.get().is_none()
                                data-testid="subtitle-off"
                                data-nav="sub-off"
                                data-primary=move || primary(active_sub.get().is_none())
                                on:click=move |_| on_sub.call(None)>
                                        <span class="track-check" aria-hidden="true">
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>
                            </span>
                                {move || t::player_subtitles_off()}
                            </button>
                        </li>
                        <For each=move || subtitles.get() key=|track| track.index
                            children=move |track| {
                                let idx = track.index;
                                let is_text = track.is_text;
                                view! {
                                    <li>
                                        <button
                                            class="hero-btn track-option"
                                            class:active=move || active_sub.get() == Some(idx)
                                            data-testid=format!("subtitle-option-{idx}")
                                            data-nav=format!("sub-{idx}")
                                            data-primary=move || primary(active_sub.get() == Some(idx))
                                            on:click=move |_| on_sub.call(Some(idx))>
                                        <span class="track-check" aria-hidden="true">
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>
                            </span>
                                            {move || subtitle_label(&track)}
                                            {(!is_text).then(|| view! {
                                                <span class="subtitle-warning">
                                                    {move || t::player_burn_in_warning()}
                                                </span>
                                            })}
                                        </button>
                                    </li>
                                }
                            } />
                    </ul>
                </div>
            })}
        </div>
    }
}
