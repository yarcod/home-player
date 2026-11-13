//! The side rail: a slim floating pill that opens with labels.
//!
//! Owned by `App`, as the one input handler drives it like everything else. The
//! rail only draws what it's told and reports what the pointer does.

use crate::i18n::t;
use crate::sections::{Section, SECTIONS};
use leptos::*;

/// The icon's inner markup, on a 24×24 grid.
fn icon(section: Section) -> &'static str {
    match section {
        Section::Home => r#"<path d="M3 11.5 12 4l9 7.5V20a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z"/>"#,
        Section::Movies => r#"<path d="M3 9h18v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM2.8 7.6l-.5-2 16-4.1a1.5 1.5 0 0 1 1.8 1.1l.6 2z"/>"#,
        Section::Tv => r#"<path d="M4 7h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2zM8 2l4 4 4-4" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
        Section::Games => r#"<path d="M7 7h10a5 5 0 0 1 4.9 4l.9 4.7a3 3 0 0 1-5.2 2.5L15.5 16h-7l-2.1 2.2a3 3 0 0 1-5.2-2.5l.9-4.7A5 5 0 0 1 7 7z"/>"#,
        Section::Apps => r#"<rect x="3" y="3" width="8" height="8" rx="2.2"/><rect x="13" y="3" width="8" height="8" rx="2.2"/><rect x="3" y="13" width="8" height="8" rx="2.2"/><rect x="13" y="13" width="8" height="8" rx="2.2"/>"#,
        // A house with a three-node circuit cut out of it, in the manner of the
        // Home Assistant mark, drawn to sit with the other solid icons.
        Section::HomeAssistant => r##"<defs><mask id="rail-ha-cut"><rect width="24" height="24" fill="#fff"/><path d="M12 22V10.6M12 17.2 8.4 13.9M12 15.4l3.6-3" fill="none" stroke="#000" stroke-width="1.4" stroke-linecap="round"/><circle cx="12" cy="10.2" r="1.6" fill="#000"/><circle cx="8.2" cy="13.6" r="1.6" fill="#000"/><circle cx="15.8" cy="12.2" r="1.6" fill="#000"/></mask></defs><path mask="url(#rail-ha-cut)" d="M11.3 2.6a1 1 0 0 1 1.4 0l9.1 8.9c.4.4.1 1-.4 1H20V20a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-7.5H2.6c-.5 0-.8-.6-.4-1z"/>"##,
        Section::Settings => r#"<path d="M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58a.49.49 0 0 0 .12-.61l-1.92-3.32a.488.488 0 0 0-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54a.484.484 0 0 0-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58a.49.49 0 0 0-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z"/>"#,
        Section::Desktop => r#"<path d="M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-6v2h3v2H7v-2h3v-2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/>"#,
    }
}

#[component]
pub fn Rail(
    /// The section on screen.
    #[prop(into)]
    current: Signal<Section>,
    #[prop(into)] open: Signal<bool>,
    /// The entry the remote or pointer is on, as an index into `SECTIONS`.
    #[prop(into)]
    cursor: Signal<usize>,
    /// Whether this host has a desktop to step aside for. A browser tab doesn't.
    desktop_available: bool,
    on_select: Callback<Section>,
    on_point: Callback<usize>,
    /// The pointer arrived at the rail, or left it.
    on_pointer: Callback<bool>,
) -> impl IntoView {
    view! {
        // The rim is part of the target: an air mouse thrown left stops at the
        // screen's edge, beside the rail rather than on it.
        <div class="rail-rim" data-no-edge-scroll on:mouseenter=move |_| on_pointer.call(true)></div>
        <nav class="rail" class:open=move || open.get() data-testid="rail" data-no-edge-scroll
             aria-label=move || t::home_rail_label()
             on:mouseenter=move |_| on_pointer.call(true)
             on:mouseleave=move |_| on_pointer.call(false)>
            {SECTIONS.iter().copied().enumerate().map(|(index, section)| {
                let unavailable = section == Section::Desktop && !desktop_available;
                view! {
                <button class="rail-item" data-testid=format!("rail-{}", section.slug())
                        tabindex="-1" aria-label=move || section.label()
                        class:current=move || current.get() == section
                        class:system=section == Section::Settings
                        class:unavailable=unavailable
                        class:focused=move || open.get() && cursor.get() == index
                        on:mouseenter=move |_| on_point.call(index)
                        on:click=move |_| on_select.call(section)>
                    <span class="rail-icon">
                        <svg viewBox="0 0 24 24" fill="currentColor" inner_html=icon(section)></svg>
                    </span>
                    <span class="rail-label">
                        {move || if unavailable { t::home_desktop_unavailable() } else { section.label() }}
                    </span>
                </button>
            }}).collect_view()}
        </nav>
        <div class="rail-scrim" class:on=move || open.get()></div>
    }
}
