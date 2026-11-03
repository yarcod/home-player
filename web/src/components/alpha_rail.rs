//! A letter rail for jumping around a long alphabetical list.
//!
//! It knows nothing about what the list holds, or how it loads or scrolls: it is
//! told where each letter starts and which position is in view, and reports the
//! position of the letter chosen. All positions are flat indices into the list.

use crate::dom_nav;
use leptos::*;
use std::collections::BTreeMap;

/// Each letter's first position in the whole list, loaded or not. Letters with
/// no titles have no entry.
pub type Letters = BTreeMap<String, usize>;

/// Where titles that don't start with a letter are filed.
pub const NON_LETTER: &str = "#";

/// For remote navigation.
pub const SCOPE: &str = ".alpha-rail";

/// Every entry, in list order. All are always rendered, because a rail that
/// reflowed as filters changed would move under the user's thumb. The exception
/// is the symbol entry, which most lists never need.
pub fn rail_labels() -> Vec<String> {
    std::iter::once(NON_LETTER.to_string())
        .chain(('A'..='Z').map(|c| c.to_string()))
        .collect()
}

/// The letter a list position falls under.
pub fn current_letter(letters: &Letters, position: usize) -> Option<String> {
    letters
        .iter()
        .filter(|(_, start)| **start <= position)
        .max_by_key(|(_, start)| **start)
        .map(|(label, _)| label.clone())
}

/// Where to scroll the rail to show an entry, or `None` if it's already in
/// sight. Leaves the entry's height spare beyond it, so what's next is visible.
pub fn scroll_to_show(top: f64, height: f64, scroll_top: f64, view_height: f64) -> Option<f64> {
    if top - height < scroll_top {
        Some((top - height).max(0.0)).filter(|to| *to != scroll_top)
    } else if top + height * 2.0 > scroll_top + view_height {
        Some(top + height * 2.0 - view_height)
    } else {
        None
    }
}

/// Scroll directly rather than with `scrollIntoView`, which would cancel a smooth
/// scroll of the list going on at the same time in Chromium.
fn keep_in_sight(rail: &web_sys::Element, label: &str) {
    let Ok(Some(entry)) = rail.query_selector(&format!(r#"[data-nav="{label}"]"#)) else {
        return;
    };
    let box_of = entry.get_bounding_client_rect();
    let scroll_top = rail.scroll_top() as f64;
    let top = box_of.top() - rail.get_bounding_client_rect().top() + scroll_top;
    if let Some(to) = scroll_to_show(top, box_of.height(), scroll_top, rail.client_height() as f64)
    {
        rail.set_scroll_top(to.round() as i32);
    }
}

#[component]
pub fn AlphaRail(
    #[prop(into)] letters: Signal<Letters>,
    /// The list position in view, which decides the highlighted letter.
    #[prop(into)]
    position: Signal<usize>,
    /// A letter was chosen; carries the position it starts at.
    on_jump: Callback<usize>,
) -> impl IntoView {
    let current = create_memo(move |_| letters.with(|l| current_letter(l, position.get())));
    let rail = create_node_ref::<html::Div>();

    create_effect(move |_| {
        if let (Some(rail), Some(label)) = (rail.get(), current.get()) {
            keep_in_sight(&rail, &label);
        }
    });

    // The buttons are built once and only their state changes: the remote's focus
    // lives on one of them, and replacing it as pages arrive would lose it.
    let buttons = rail_labels()
        .into_iter()
        .map(|label| {
            let start = {
                let label = label.clone();
                create_memo(move |_| letters.with(|l| l.get(&label).copied()))
            };
            let is_current = {
                let label = label.clone();
                create_memo(move |_| current.with(|c| c.as_deref() == Some(label.as_str())))
            };
            let is_symbol = label == NON_LETTER;
            view! {
                <button class="alpha-rail-letter" data-nav=label.clone()
                        class:current=is_current
                        class:absent=move || is_symbol && start.get().is_none()
                        disabled=move || start.get().is_none()
                        aria-current=move || is_current.get().then_some("true")
                        on:click=move |_| {
                            let Some(index) = start.get_untracked() else { return };
                            // Focus goes where the jump goes, or the remote's next
                            // press would still be steering the rail.
                            dom_nav::release(SCOPE);
                            on_jump.call(index);
                        }>
                    {label}
                </button>
            }
        })
        .collect_view();

    view! {
        <div class="alpha-rail" data-testid="alpha-rail" data-no-edge-scroll node_ref=rail
             style:display=move || letters.with(|l| l.is_empty()).then_some("none")>
            {buttons}
        </div>
    }
}
