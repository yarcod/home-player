//! What the remote's ≡ key opens on a card: the things that can be done with
//! it, as a right click would give on a desktop.

use crate::dom_nav;
use crate::model::{Item, ItemType};
use leptos::*;

/// The menu's root, for remote navigation.
pub const CONTEXT_SCOPE: &str = ".context-menu";

/// The first entry's label: what Select on the card would do.
pub fn primary_label(item: &Item) -> &'static str {
    if item.is_browse_entry() || item.is_requests_overflow() {
        return "Open";
    }
    match item.item_type {
        ItemType::Series | ItemType::App => "Open",
        ItemType::Upcoming => "Details",
        _ => "Play",
    }
}

/// Whether the menu offers More info besides its first entry. Not where the
/// first entry already is the details, or there are none.
pub fn offers_info(item: &Item) -> bool {
    !(item.is_browse_entry()
        || item.is_requests_overflow()
        || matches!(item.item_type, ItemType::Series | ItemType::Upcoming))
}

#[component]
pub fn ContextMenu(
    item: Item,
    on_primary: Callback<()>,
    on_info: Callback<()>,
    on_close: Callback<()>,
) -> impl IntoView {
    dom_nav::after_render(|| dom_nav::enter(CONTEXT_SCOPE, "context-menu"));
    let primary = primary_label(&item);
    let info = offers_info(&item);
    view! {
        <div class="context-menu" data-testid="context-menu" on:click=move |_| on_close.call(())>
            <div class="context-panel" on:click=|e| e.stop_propagation()>
                <h1 class="context-title">{item.title.clone()}</h1>
                <button class="hero-btn context-option" data-nav="primary" data-primary
                        data-testid="context-primary" on:click=move |_| on_primary.call(())>
                    {primary}
                </button>
                {info.then(|| view! {
                    <button class="hero-btn context-option" data-nav="info" data-testid="context-info"
                            on:click=move |_| on_info.call(())>"More info"</button>
                })}
                <button class="hero-btn context-option" data-nav="close" data-testid="context-close"
                        on:click=move |_| on_close.call(())>"Close"</button>
            </div>
        </div>
    }
}
