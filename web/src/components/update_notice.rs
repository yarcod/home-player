//! A quiet line saying unattended updates have stopped.
//!
//! It is not a control: no focus, no remote target, and it floats over the
//! corner so the rows never move for it.

use crate::api::Notice;
use crate::i18n;
use leptos::*;

/// What a notice says in the current language: by its code, else the backend's
/// own English for a code this build doesn't know.
pub fn notice_text(notice: &Notice) -> String {
    i18n::tr_opt(&format!("update-{}", notice.code)).unwrap_or_else(|| notice.message.clone())
}

#[component]
pub fn UpdateNotice(notice: Signal<Option<Notice>>) -> impl IntoView {
    view! {
        <div aria-live="polite">
            {move || notice.get().map(|n| view! {
                <p class="update-notice" data-testid="update-notice">{move || notice_text(&n)}</p>
            })}
        </div>
    }
}
