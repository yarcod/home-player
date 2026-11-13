//! A chip that opens a menu of filters. It takes its filters as data and knows
//! nothing about what they filter: a screen learns of a choice from `state`.

use crate::dom_nav;
use crate::i18n::t;
use crate::nav::Direction;
use crate::scroll;
use leptos::*;
use std::cell::Cell;
use std::collections::BTreeMap;
use wasm_bindgen::JsCast;

/// The menu's root, for remote navigation.
pub const MENU_SCOPE: &str = ".filter-menu";

#[derive(Clone, Debug, PartialEq)]
pub struct FilterOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FilterKind {
    /// On or off: choosing it again clears it.
    Toggle,
    /// One of several, where an option with an empty value means no filter.
    OneOf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FilterGroup {
    pub key: String,
    pub kind: FilterKind,
    pub options: Vec<FilterOption>,
}

/// What's chosen, by group key. A group with no entry filters nothing.
pub type FilterState = BTreeMap<String, String>;

/// `state` after choosing `value` in `group`.
pub fn choose(state: &FilterState, group: &FilterGroup, value: &str) -> FilterState {
    let mut next = state.clone();
    let clears = match group.kind {
        FilterKind::Toggle => state.get(&group.key).is_some_and(|v| v == value),
        FilterKind::OneOf => value.is_empty(),
    };
    if clears {
        next.remove(&group.key);
    } else {
        next.insert(group.key.clone(), value.to_string());
    }
    next
}

/// Whether `value` is what `group` has chosen. The empty option is, while the
/// group is unset.
pub fn is_chosen(state: &FilterState, group: &FilterGroup, value: &str) -> bool {
    state.get(&group.key).map(String::as_str).unwrap_or("") == value
}

/// What the chip reads: everything active, in the menu's order, so a filtered
/// list never looks like the whole library. A value the menu doesn't list shows
/// as itself for the same reason.
pub fn chip_label(groups: &[FilterGroup], state: &FilterState) -> String {
    let active: Vec<String> = groups
        .iter()
        .filter_map(|group| {
            let value = state.get(&group.key)?;
            let option = group.options.iter().find(|o| o.value == *value);
            Some(option.map_or_else(|| value.clone(), |o| o.label.clone()))
        })
        .collect();
    if active.is_empty() {
        t::browse_filters()
    } else {
        active.join(" · ")
    }
}

/// The menu on screen, for the app's input handler to reach. The app has one
/// input handler and this is how it asks about a menu it didn't create.
#[derive(Clone, Copy)]
struct Handle {
    open: RwSignal<bool>,
    chip: NodeRef<html::Button>,
}

thread_local! {
    static ON_SCREEN: Cell<Option<Handle>> = const { Cell::new(None) };
}

/// Whether a menu is open, and so owns the remote.
pub fn is_open() -> bool {
    ON_SCREEN.get().is_some_and(|m| m.open.try_get_untracked().unwrap_or(false))
}

/// Shut the menu and put focus back on its chip, where the remote carries on.
pub fn close() {
    if !is_open() {
        return;
    }
    let Some(menu) = ON_SCREEN.get() else { return };
    menu.open.set(false);
    if let Some(chip) = menu.chip.get_untracked() {
        let _ = chip.focus();
    }
}

/// A press while the menu is open.
pub fn press(dir: Direction) {
    match dir {
        Direction::Up | Direction::Down => dom_nav::step(MENU_SCOPE, dir),
        Direction::Select => {
            // A pointer can leave focus outside the menu; the next press picks it up.
            if !dom_nav::activate(MENU_SCOPE) {
                dom_nav::enter_at(MENU_SCOPE, ".active");
            }
        }
        Direction::Back => close(),
        // The menu hangs below the chip, so Left is a move off the chip: shut
        // the menu and go on to whatever sits to its left, if anything does.
        Direction::Left => {
            close();
            focus_left_of_chip();
        }
        _ => {}
    }
}

/// Focus the control just before the chip on its line, if there is one.
fn focus_left_of_chip() {
    let Some(chip) = ON_SCREEN.get().and_then(|m| m.chip.get_untracked()) else { return };
    let chip: &web_sys::Element = chip.as_ref();
    let Some(line) = chip.parent_element().and_then(|anchor| anchor.parent_element()) else { return };
    let Ok(list) = line.query_selector_all("[data-nav]:not([disabled])") else { return };
    let controls: Vec<web_sys::HtmlElement> = (0..list.length())
        .filter_map(|i| list.item(i))
        .filter_map(|node| node.dyn_into::<web_sys::HtmlElement>().ok())
        .collect();
    let at = controls.iter().position(|el| {
        let el: &web_sys::Element = el.as_ref();
        el == chip
    });
    if let Some(before) = at.and_then(|i| i.checked_sub(1)).and_then(|i| controls.get(i)) {
        let _ = before.focus();
    }
}

fn option_button(group: FilterGroup, option: FilterOption, state: RwSignal<FilterState>) -> impl IntoView {
    let key = format!("filter-{}-{}", group.key, option.value);
    let FilterOption { value, label } = option;
    let for_class = (group.clone(), value.clone());
    view! {
        // Only its class follows the state. Redrawing the option would take focus
        // off the one just chosen, and the menu stays up for the next.
        <button class="filter-option" data-nav=key
                class:active=move || state.with(|s| is_chosen(s, &for_class.0, &for_class.1))
                // Pointing is focusing, or two options would be lit at once.
                on:mouseenter=|e| {
                    if scroll::hover_is_genuine() {
                        let _ = event_target::<web_sys::HtmlElement>(&e).focus();
                    }
                }
                on:click=move |_| state.update(|s| *s = choose(s, &group, &value))>
            {label}
        </button>
    }
}

#[component]
pub fn FilterMenu(groups: Signal<Vec<FilterGroup>>, state: RwSignal<FilterState>) -> impl IntoView {
    let open = create_rw_signal(false);
    let chip = create_node_ref::<html::Button>();
    ON_SCREEN.set(Some(Handle { open, chip }));
    // A screen can go with its menu up, by Home or the rail. The presses after
    // that must not be handed to a menu that's gone.
    on_cleanup(move || {
        if ON_SCREEN.get().is_some_and(|m| m.open == open) {
            ON_SCREEN.set(None);
        }
    });

    let toggle = move |_| {
        if is_open() {
            close();
        } else {
            open.set(true);
            dom_nav::after_render(|| dom_nav::enter_at(MENU_SCOPE, ".active"));
        }
    };

    view! {
        <div class="filter-anchor">
            <button class="filter-chip" data-nav="filters" data-testid="filter-chip" node_ref=chip
                    aria-haspopup="menu" aria-expanded=move || open.get().to_string()
                    on:click=toggle>
                <span>{move || chip_label(&groups.get(), &state.get())}</span>
                <svg class="filter-chip-arrow" viewBox="0 0 24 24" fill="none" stroke="currentColor"
                     stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="m5 9 7 7 7-7"/>
                </svg>
            </button>
            {move || open.get().then(|| view! {
                <div class="filter-scrim" on:click=|_| close()></div>
                <div class="filter-menu" role="menu" data-testid="filter-menu">
                    {groups.get().into_iter().map(|group| {
                        let options = group.options.clone();
                        view! {
                            <div class="filter-group">
                                {options.into_iter()
                                    .map(|option| option_button(group.clone(), option, state))
                                    .collect_view()}
                            </div>
                        }
                    }).collect_view()}
                </div>
            })}
        </div>
    }
}
