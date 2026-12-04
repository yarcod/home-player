//! Remote navigation over a screen's real buttons.
//!
//! Screens with a few controls (the detail overlay, the launch prompts, the
//! library's filters) mark them `data-nav` and move actual DOM focus. Select then
//! clicks what has focus, so the remote and the mouse run the same handler and
//! there is no second list of controls to keep in step with the markup.

use crate::nav::Direction;
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, NodeList};

thread_local! {
    /// The screen being navigated and its focused control. A screen can re-render
    /// while open, as the overlay does on install progress, and focus must survive.
    static POSITION: RefCell<(String, String)> = const { RefCell::new((String::new(), String::new())) };
}

/// Where to go from `current` among `count` controls. Stops at the ends: wrapping
/// around would send a press meant for one end of a short row to the other.
pub fn next_index(current: Option<usize>, count: usize, dir: Direction) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let Some(at) = current else { return Some(0) };
    Some(match dir {
        Direction::Left | Direction::Up => at.saturating_sub(1),
        Direction::Right | Direction::Down => (at + 1).min(count - 1),
        _ => at,
    })
}

fn controls(scope: &str) -> Vec<HtmlElement> {
    let selector = format!("{scope} [data-nav]:not([disabled])");
    let document = gloo_utils::document();
    let Ok(list): Result<NodeList, _> = document.query_selector_all(&selector) else {
        return Vec::new();
    };
    (0..list.length())
        .filter_map(|i| list.item(i))
        .filter_map(|node| node.dyn_into::<HtmlElement>().ok())
        .collect()
}

fn active_index(items: &[HtmlElement]) -> Option<usize> {
    let active = gloo_utils::document().active_element()?;
    items.iter().position(|el| {
        let el: &web_sys::Element = el.as_ref();
        el == &active
    })
}

/// Focus `el` and remember it, for screens that work out their own moves.
pub fn focus(el: &HtmlElement) {
    let _ = el.focus();
    if let Some(key) = el.get_attribute("data-nav") {
        POSITION.with(|p| p.borrow_mut().1 = key);
    }
}

/// Focus the screen identified by `key`: its last control if it was already open,
/// otherwise the one marked `data-primary`, otherwise the first.
pub fn enter(scope: &str, key: &str) {
    let items = controls(scope);
    let remembered = POSITION.with(|p| {
        let mut p = p.borrow_mut();
        if p.0 != key {
            *p = (key.to_string(), String::new());
        }
        p.1.clone()
    });
    let target = items
        .iter()
        .find(|el| el.get_attribute("data-nav").as_deref() == Some(remembered.as_str()))
        .or_else(|| items.iter().find(|el| el.has_attribute("data-primary")))
        .or_else(|| items.first());
    if let Some(el) = target {
        focus(el);
    }
}

/// Move focus within `scope`.
pub fn step(scope: &str, dir: Direction) {
    let items = controls(scope);
    if let Some(index) = next_index(active_index(&items), items.len(), dir) {
        focus(&items[index]);
    }
}

/// Where to go from `at` in a grid of `count` controls laid out `columns` wide.
/// None at an edge, so the caller can hand the press on — Left off the first
/// column opens the rail.
pub fn grid_index(at: usize, count: usize, columns: usize, dir: Direction) -> Option<usize> {
    let columns = columns.max(1);
    match dir {
        Direction::Left if at % columns > 0 => Some(at - 1),
        Direction::Right if at % columns < columns - 1 && at + 1 < count => Some(at + 1),
        Direction::Up if at >= columns => Some(at - columns),
        // Down from a row above a short last row lands on that row's last tile.
        Direction::Down if at / columns < (count.saturating_sub(1)) / columns => {
            Some((at + columns).min(count - 1))
        }
        _ => None,
    }
}

/// Move focus within a grid of controls. False when the press went off an
/// edge, or focus was not in `scope` (it is then put on the first control).
pub fn step_grid(scope: &str, columns: usize, dir: Direction) -> bool {
    let items = controls(scope);
    let Some(at) = active_index(&items) else {
        if let Some(first) = items.first() {
            focus(first);
        }
        return false;
    };
    match grid_index(at, items.len(), columns, dir) {
        Some(next) => {
            focus(&items[next]);
            true
        }
        None => false,
    }
}

/// Focus the control in `scope` matching `selector`, or its first if none does.
/// For arriving somewhere meaningful rather than always at the top.
pub fn enter_at(scope: &str, selector: &str) {
    let items = controls(scope);
    let target = items
        .iter()
        .find(|el| el.matches(selector).unwrap_or(false))
        .or_else(|| items.first());
    if let Some(el) = target {
        focus(el);
    }
}

/// Whether `scope` has any controls to go to.
pub fn has_controls(scope: &str) -> bool {
    !controls(scope).is_empty()
}

/// Whether focus is on one of `scope`'s controls.
pub fn has_focus(scope: &str) -> bool {
    active_index(&controls(scope)).is_some()
}

/// Click the focused control in `scope`. False if focus is elsewhere.
pub fn activate(scope: &str) -> bool {
    let items = controls(scope);
    match active_index(&items) {
        Some(index) => {
            items[index].click();
            true
        }
        None => false,
    }
}

/// Hand focus back to whatever the app's own navigation is driving.
pub fn release(scope: &str) {
    let items = controls(scope);
    if let Some(index) = active_index(&items) {
        let _ = items[index].blur();
    }
}

/// Run `f` after the current render has reached the DOM.
pub fn after_render(f: impl FnOnce() + 'static) {
    leptos::set_timeout(f, std::time::Duration::from_millis(0));
}
