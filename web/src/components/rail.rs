//! The side rail: a slim floating pill that opens with labels.
//!
//! Owned by `App`, as the one input handler drives it like everything else. The
//! rail only draws what it's told and reports what the pointer does.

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
             aria-label="Sections"
             on:mouseenter=move |_| on_pointer.call(true)
             on:mouseleave=move |_| on_pointer.call(false)>
            {SECTIONS.iter().copied().enumerate().map(|(index, section)| view! {
                <button class="rail-item" data-testid=format!("rail-{}", section.label().to_lowercase())
                        tabindex="-1" aria-label=section.label()
                        class:current=move || current.get() == section
                        class:focused=move || open.get() && cursor.get() == index
                        on:mouseenter=move |_| on_point.call(index)
                        on:click=move |_| on_select.call(section)>
                    <span class="rail-icon">
                        <svg viewBox="0 0 24 24" fill="currentColor" inner_html=icon(section)></svg>
                    </span>
                    <span class="rail-label">{section.label()}</span>
                </button>
            }).collect_view()}
        </nav>
        <div class="rail-scrim" class:on=move || open.get()></div>
    }
}
