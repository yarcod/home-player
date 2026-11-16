//! Subtitles drawn by the app: large, outlined, above the video and below the
//! capsule. The selected `<track>` is Hidden; PlayerView feeds this layer from
//! its `cuechange` events.

use crate::player_fmt::CueSpan;
use leptos::*;

#[component]
pub fn SubtitleLayer(lines: Signal<Vec<Vec<CueSpan>>>, raised: Signal<bool>) -> impl IntoView {
    view! {
        <div class="subtitle-layer" class:raised=move || raised.get()>
            {move || lines.get().into_iter()
                .filter(|l| !l.is_empty())
                .map(|line| view! {
                    <div class="subtitle-line">
                        {line.into_iter().map(|s| if s.italic {
                            view! { <i>{s.text}</i> }.into_view()
                        } else {
                            s.text.into_view()
                        }).collect_view()}
                    </div>
                })
                .collect_view()}
        </div>
    }
}
