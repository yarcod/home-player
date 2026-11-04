//! The settings screen. There's little to choose yet, but what the app is set to
//! has somewhere to be read, and language is the first thing that will change.

use leptos::*;

#[component]
pub fn SettingsScreen(
    /// The backend this client talks to.
    base: String,
) -> impl IntoView {
    view! {
        <section class="settings-screen" data-testid="settings">
            <h1 class="browse-title">"Settings"</h1>
            <dl class="settings-list">
                <div class="settings-row">
                    <dt>"Language"</dt>
                    <dd>"English"<small>"Genres use this language too. Swedish is coming."</small></dd>
                </div>
                <div class="settings-row">
                    <dt>"Server"</dt>
                    <dd>{base}</dd>
                </div>
                <div class="settings-row">
                    <dt>"Version"</dt>
                    <dd>{env!("CARGO_PKG_VERSION")}</dd>
                </div>
            </dl>
        </section>
    }
}
