//! A quiet line saying unattended updates have stopped.
//!
//! It is not a control: no focus, no remote target, and it floats over the
//! corner so the rows never move for it.

use leptos::*;

#[component]
pub fn UpdateNotice(notice: Signal<Option<String>>) -> impl IntoView {
    view! {
        <div aria-live="polite">
            {move || notice.get().map(|text| view! {
                <p class="update-notice" data-testid="update-notice">{text}</p>
            })}
        </div>
    }
}
