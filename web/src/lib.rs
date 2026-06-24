use leptos::*;

pub mod api;
pub mod bridge;
pub mod components;
pub mod config;
pub mod dispatch;
pub mod hero;
pub mod input;
pub mod live;
pub mod model;
pub mod nav;
pub mod player;

#[component]
pub fn App() -> impl IntoView {
    view! {
        <main id="home-player-root" data-testid="root">
            <h1 class="boot">"Home Player"</h1>
        </main>
    }
}
