use crate::player::attach_source;
use leptos::*;
use leptos::html::Video;
use web_sys::HtmlVideoElement;

#[component]
pub fn PlayerView(url: String, on_close: Callback<()>) -> impl IntoView {
    let video_ref: NodeRef<Video> = create_node_ref();
    let url_for_effect = url.clone();
    create_effect(move |_| {
        if let Some(el) = video_ref.get() {
            let video: &HtmlVideoElement = &el;
            attach_source(video, &url_for_effect);
        }
    });
    view! {
        <div class="player-scrim" data-testid="player">
            <video node_ref=video_ref class="player-video" controls autoplay=true playsinline=true />
            <button class="player-close" data-testid="player-close"
                on:click=move |_| on_close.call(())>"Close"</button>
        </div>
    }
}
