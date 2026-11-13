use crate::api::SubtitleTrack;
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

/// Subtitle track picker shown over the player. `active` is the selected
/// stream index (None = off); selecting reports through `on_select` and the
/// parent decides between side-loading (text) and re-negotiation (bitmap).
#[component]
pub fn SubtitleMenu(
    subtitles: Vec<SubtitleTrack>,
    active: Option<i64>,
    on_select: Callback<Option<i64>>,
    on_close: Callback<()>,
) -> impl IntoView {
    view! {
        <div class="overlay-scrim subtitle-menu" data-testid="subtitle-menu">
            <div class="overlay-panel subtitle-panel">
                <div class="overlay-body">
                    <h1 class="overlay-title">{move || t::player_subtitles()}</h1>
                    <ul class="subtitle-options">
                        <li>
                            <button
                                class="hero-btn subtitle-option"
                                class:active=active.is_none()
                                data-testid="subtitle-off"
                                data-nav="sub-off"
                                data-primary=active.is_none().then_some("")
                                on:click=move |_| on_select.call(None)>
                                {move || t::player_subtitles_off()}
                            </button>
                        </li>
                        {subtitles.into_iter().map(|track| {
                            let idx = track.index;
                            let label_track = track.clone();
                            let is_active = active == Some(idx);
                            view! {
                                <li>
                                    <button
                                        class="hero-btn subtitle-option"
                                        class:active=is_active
                                        data-testid=format!("subtitle-option-{idx}")
                                        data-nav=format!("sub-{idx}")
                                        data-primary=is_active.then_some("")
                                        on:click=move |_| on_select.call(Some(idx))>
                                        {move || subtitle_label(&label_track)}
                                        {(!track.is_text).then(|| view! {
                                            <span class="subtitle-warning">
                                                {move || t::player_burn_in_warning()}
                                            </span>
                                        })}
                                    </button>
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                    <div class="overlay-actions">
                        <button class="hero-btn" data-testid="subtitle-menu-close" data-nav="sub-close"
                            on:click=move |_| on_close.call(())>{move || t::player_close()}</button>
                    </div>
                </div>
            </div>
        </div>
    }
}
