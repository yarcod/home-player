//! What the remote's ≡ key opens on a card: the things that can be done with
//! it, as a right click would give on a desktop.

use crate::dom_nav;
use crate::i18n::t;
use crate::model::{ActionType, Item, ItemType};
use crate::nav::Direction;
use leptos::*;

/// The menu's root, for remote navigation.
pub const CONTEXT_SCOPE: &str = ".context-menu";

/// The first entry's label: what Select on the card would do.
pub fn primary_label(item: &Item) -> String {
    if item.is_browse_entry() || item.is_requests_overflow() {
        return t::browse_context_open();
    }
    match item.item_type {
        ItemType::Series | ItemType::App => t::browse_context_open(),
        ItemType::Upcoming => t::browse_context_details(),
        ItemType::Game => t::browse_context_play_game(),
        _ => t::browse_context_play(),
    }
}

/// Whether the menu offers More info besides its first entry. Not where the
/// first entry already is the details, or there are none.
pub fn offers_info(item: &Item) -> bool {
    !(item.is_browse_entry()
        || item.is_requests_overflow()
        || matches!(item.item_type, ItemType::Series | ItemType::Upcoming))
}

/// Whether a press opens a card's menu: ≡, Info, and Select held (which input
/// turns into ≡).
pub fn opens_menu(dir: Direction) -> bool {
    matches!(dir, Direction::Menu | Direction::Info)
}

/// What marking this item would set `played` to, or None where it cannot be
/// marked: only Jellyfin knows what has been watched.
pub fn watched_target(item: &Item) -> Option<bool> {
    let marked = item.id.starts_with("jellyfin:")
        && matches!(item.item_type, ItemType::Movie | ItemType::Episode | ItemType::Series);
    marked.then(|| !item.metadata.get("played").and_then(|v| v.as_bool()).unwrap_or(false))
}

/// "Mark as watched" or "Mark as unwatched": the opposite of how it stands.
pub fn watched_label(mark_played: bool) -> String {
    if mark_played {
        t::browse_context_mark_watched()
    } else {
        t::browse_context_mark_unwatched()
    }
}

/// Whether the item has a resume point to remove: it is in the Continue Watching
/// row or part watched.
pub fn has_resume_point(item: &Item, in_continue_row: bool) -> bool {
    item.id.starts_with("jellyfin:") && (in_continue_row || item.progress.unwrap_or(0.0) > 0.0)
}

/// Whether the menu offers to get the gaming PC ready for this card: a game
/// that streams, while nothing is keeping the PC already (`keeping`; the menu
/// then offers to cancel that instead).
pub fn offers_prepare(item: &Item, keeping: bool) -> bool {
    !keeping && item.item_type == ItemType::Game && item.action.action_type == ActionType::Moonlight
}

#[component]
pub fn ContextMenu(
    item: Item,
    on_primary: Callback<()>,
    on_info: Callback<()>,
    on_close: Callback<()>,
    /// Sets the item watched (true) or unwatched (false). Offered when given.
    #[prop(default = None)] on_watched: Option<Callback<bool>>,
    #[prop(default = None)] on_remove_resume: Option<Callback<()>>,
    /// Claims the GPU and wakes the gaming PC for this game, without playing it.
    #[prop(default = None)] on_prepare: Option<Callback<()>>,
    /// Only while the gaming PC is being kept awake for a game.
    #[prop(default = None)] on_cancel_waking: Option<Callback<()>>,
) -> impl IntoView {
    dom_nav::after_render(|| dom_nav::enter(CONTEXT_SCOPE, "context-menu"));
    let for_label = item.clone();
    let info = offers_info(&item);
    let mark_played = watched_target(&item).unwrap_or(true);
    view! {
        <div class="context-menu" data-testid="context-menu" on:click=move |_| on_close.call(())>
            <div class="context-panel" on:click=|e| e.stop_propagation()>
                <h1 class="context-title">{item.title.clone()}</h1>
                <button class="hero-btn context-option" data-nav="primary" data-primary
                        data-testid="context-primary" on:click=move |_| on_primary.call(())>
                    {move || primary_label(&for_label)}
                </button>
                {info.then(|| view! {
                    <button class="hero-btn context-option" data-nav="info" data-testid="context-info"
                            on:click=move |_| on_info.call(())>{move || t::browse_context_more_info()}</button>
                })}
                {on_watched.map(|cb| view! {
                    <button class="hero-btn context-option" data-nav="watched" data-testid="context-watched"
                            on:click=move |_| cb.call(mark_played)>{move || watched_label(mark_played)}</button>
                })}
                {on_remove_resume.map(|cb| view! {
                    <button class="hero-btn context-option" data-nav="resume" data-testid="context-remove-resume"
                            on:click=move |_| cb.call(())>{move || t::browse_context_remove_resume()}</button>
                })}
                {on_prepare.map(|cb| view! {
                    <button class="hero-btn context-option" data-nav="prepare" data-testid="context-prepare"
                            on:click=move |_| cb.call(())>{move || t::browse_context_prepare()}</button>
                })}
                {on_cancel_waking.map(|cb| view! {
                    <button class="hero-btn context-option" data-nav="cancel-waking" data-testid="context-cancel-waking"
                            on:click=move |_| cb.call(())>{move || t::browse_context_cancel_waking()}</button>
                })}
                <button class="hero-btn context-option" data-nav="close" data-testid="context-close"
                        on:click=move |_| on_close.call(())>{move || t::browse_context_close()}</button>
            </div>
        </div>
    }
}
