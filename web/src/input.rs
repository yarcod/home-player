use crate::nav::Direction;
use leptos::leptos_dom::helpers::{set_timeout_with_handle, TimeoutHandle};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{KeyboardEvent, MouseEvent};

/// Parse a `{dir, source}` event object from window.__HOMEPLAYER_INPUT__.
pub fn parse_input_event(evt: &JsValue) -> Option<Direction> {
    let dir = js_sys::Reflect::get(evt, &JsValue::from_str("dir")).ok()?;
    Direction::from_str(&dir.as_string()?)
}

/// Map a browser keyboard key to a direction.
///
/// Besides a keyboard, this is how a 2.4 GHz air mouse remote reaches the UI:
/// its dongle is a USB keyboard + mouse, and its keys arrive as the HID
/// consumer-page codes a TV box expects. Those are named in the browser the
/// way they are below (the `Go*` spellings are older WebKit's).
///
/// The remote this is laid out for (a G60S-style air mouse) has one key marked
/// both Back and Home, and a DEL key. The shared key is Home — the one place
/// you always want to reach — so DEL, as the next most backwards-looking key,
/// is Back.
pub fn key_to_direction(key: &str) -> Option<Direction> {
    match key {
        "ArrowUp" => Some(Direction::Up),
        "ArrowDown" => Some(Direction::Down),
        "ArrowLeft" => Some(Direction::Left),
        "ArrowRight" => Some(Direction::Right),
        "Enter" => Some(Direction::Select),
        // DEL on the remote; Escape and Backspace on a keyboard.
        "Escape" | "Backspace" | "Delete" => Some(Direction::Back),
        // The remote's shared Back/Home key, under whichever of AC Back and
        // AC Home it sends. The keyboard's Home key stays out of it: it means
        // "start of line", not "homescreen".
        "BrowserBack" | "GoBack" | "BrowserHome" | "GoHome" => Some(Direction::Home),
        // The remote's ≡ key is the keyboard Menu key.
        "ContextMenu" => Some(Direction::Menu),
        "i" | "I" => Some(Direction::Info),
        // Space is the near-universal play/pause; k matches every video site
        // people already have muscle memory for, and the Media* keys are what
        // a remote or headset transport key sends — some send play and pause
        // separately, which toggling handles the same.
        " " | "Spacebar" | "k" | "K" | "MediaPlayPause" | "MediaPlay" | "MediaPause" => {
            Some(Direction::PlayPause)
        }
        _ => None,
    }
}

/// What a key does while a text field has focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKey {
    /// Leaves the field: the app acts on it.
    Dir(Direction),
    /// Neither the app nor the field acts on it.
    Swallow,
    /// The field's own: typing, Backspace, moving the caret.
    Type,
}

/// Keys in a text field. Almost all of them are typing, so only the few that
/// leave the field reach the app: Down and OK go to the first result,
/// Escape or the remote's Back is Back, and its Home is Home. The remote's
/// Back key sends "Delete", so that is Back too (clear, then close); Backspace
/// edits, as it would anywhere, but on an empty field there is nothing left
/// to edit and it is Back as well.
pub fn field_key(key: &str, field_empty: bool) -> FieldKey {
    match key {
        "ArrowDown" | "Enter" => FieldKey::Dir(Direction::Down),
        "Escape" | "Delete" | "BrowserBack" | "GoBack" => FieldKey::Dir(Direction::Back),
        "Backspace" if field_empty => FieldKey::Dir(Direction::Back),
        // The remote's shared Back/Home key, when it sends AC Home.
        "BrowserHome" | "GoHome" => FieldKey::Dir(Direction::Home),
        "ArrowUp" => FieldKey::Swallow,
        _ => FieldKey::Type,
    }
}

/// Whether a text field has focus, so keys are typing rather than navigation.
pub fn typing_in_field() -> bool {
    let Some(active) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.active_element()) else {
        return false;
    };
    match active.tag_name().to_ascii_lowercase().as_str() {
        "textarea" => true,
        "input" => !matches!(
            active.get_attribute("type").unwrap_or_default().as_str(),
            "button" | "checkbox" | "radio" | "range" | "submit" | "reset"
        ),
        _ => false,
    }
}

/// Whether the focused text field holds nothing.
pub fn field_is_empty() -> bool {
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element())
        .map(|a| {
            if let Some(i) = a.dyn_ref::<web_sys::HtmlInputElement>() {
                i.value().is_empty()
            } else if let Some(t) = a.dyn_ref::<web_sys::HtmlTextAreaElement>() {
                t.value().is_empty()
            } else {
                false
            }
        })
        .unwrap_or(false)
}

/// The one character a key types, if it types one and no modifier changes
/// what it means. Whitespace is left out: Space stays play/pause.
pub fn printable_char(key: &str, modified: bool) -> Option<char> {
    let mut chars = key.chars();
    let c = chars.next()?;
    if modified || chars.next().is_some() || c.is_whitespace() || c.is_control() {
        return None;
    }
    Some(c)
}

type TextEntry = Rc<dyn Fn(char) -> bool>;

thread_local! {
    /// Who takes a typed character outside any field (the homescreen opens
    /// search with it). Returns whether it took it.
    static TEXT_ENTRY: RefCell<Option<TextEntry>> = const { RefCell::new(None) };
}

/// Hand typed characters to `f` before they are read as keys. `f` returns
/// false to let the key mean what it always has.
pub fn set_text_entry(f: impl Fn(char) -> bool + 'static) {
    TEXT_ENTRY.with(|t| *t.borrow_mut() = Some(Rc::new(f)));
}

fn offer_text(c: char) -> bool {
    let entry = TEXT_ENTRY.with(|t| t.borrow().clone());
    entry.is_some_and(|f| f(c))
}

/// Map a mouse button (`MouseEvent.button`) that means something other than
/// pointing to a direction.
///
/// The air mouse sends its shared Back/Home key as the right mouse button, so
/// right-click is Home here. It only applies while the homescreen is in front:
/// over a game it stays a right click. Left (0) is the pointer's own click, and
/// the side Back button (3) already goes through session history, which
/// `history.rs` turns into Back.
pub fn mouse_button_to_direction(button: i16) -> Option<Direction> {
    match button {
        2 => Some(Direction::Home),
        _ => None,
    }
}

/// How long Select must stay down to count as a long press.
pub const LONG_PRESS_MS: u32 = 500;

/// What a Select held for `held_ms` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Short,
    Long,
}

pub fn classify_press(held_ms: u32) -> Press {
    if held_ms >= LONG_PRESS_MS {
        Press::Long
    } else {
        Press::Short
    }
}

/// Where the Select key is in a press. Select acts on keyup so a hold can mean
/// something else; a key held long enough opens the menu while still down, and
/// its keyup is then spent.
enum SelectKey {
    Up,
    Down(TimeoutHandle),
    LongFired,
}

/// Install the input surface: the global the shell calls, plus keyboard and
/// mouse-button fallbacks.
pub fn register_input<F>(on_dir: F)
where
    F: Fn(Direction) + Clone + 'static,
{
    let win = match web_sys::window() {
        Some(w) => w,
        None => return,
    };

    // window.__HOMEPLAYER_INPUT__(evt)
    let cb = on_dir.clone();
    let input_fn = Closure::<dyn Fn(JsValue)>::new(move |evt: JsValue| {
        if let Some(dir) = parse_input_event(&evt) {
            cb(dir);
        }
    });
    let _ = js_sys::Reflect::set(&win, &"__HOMEPLAYER_INPUT__".into(), input_fn.as_ref());
    input_fn.forget();

    // keydown fallback
    let select_key = Rc::new(RefCell::new(SelectKey::Up));
    let cb2 = on_dir.clone();
    let select_down = select_key.clone();
    let key_fn = Closure::<dyn Fn(KeyboardEvent)>::new(move |e: KeyboardEvent| {
        if typing_in_field() {
            match field_key(&e.key(), field_is_empty()) {
                FieldKey::Dir(dir) => {
                    e.prevent_default();
                    // A held Backspace that has emptied the field must not
                    // carry on and close the screen too.
                    if e.key() == "Backspace" && e.repeat() {
                        return;
                    }
                    if e.key() == "Enter" {
                        // The field spent this OK on leaving for the first
                        // result. Its repeats and release land there, outside
                        // the field, and must not select it too.
                        if let SelectKey::Down(old) =
                            std::mem::replace(&mut *select_down.borrow_mut(), SelectKey::LongFired)
                        {
                            old.clear();
                        }
                    }
                    cb2(dir);
                }
                FieldKey::Swallow => e.prevent_default(),
                FieldKey::Type => {}
            }
            return;
        }
        let modified = e.ctrl_key() || e.alt_key() || e.meta_key();
        if let Some(c) = printable_char(&e.key(), modified) {
            if offer_text(c) {
                e.prevent_default();
                return;
            }
        }
        if let Some(dir) = key_to_direction(&e.key()) {
            // Also stops BrowserBack navigating and the Menu key opening a
            // context menu on top of the one press we act on.
            e.prevent_default();
            if dir == Direction::Select {
                // Typematic repeats of a held key are part of the one press.
                if e.repeat() && !matches!(*select_down.borrow(), SelectKey::Up) {
                    return;
                }
                if let SelectKey::Down(old) = &*select_down.borrow() {
                    old.clear();
                }
                let (state, cb) = (select_down.clone(), cb2.clone());
                let timer = set_timeout_with_handle(
                    move || {
                        *state.borrow_mut() = SelectKey::LongFired;
                        cb(Direction::Menu);
                    },
                    Duration::from_millis(LONG_PRESS_MS as u64),
                );
                *select_down.borrow_mut() = match timer {
                    Ok(h) => SelectKey::Down(h),
                    // No timer, no long press: act at once as before.
                    Err(_) => {
                        cb2(dir);
                        SelectKey::Up
                    }
                };
                return;
            }
            cb2(dir);
        }
    });
    let _ = win.add_event_listener_with_callback("keydown", key_fn.as_ref().unchecked_ref());
    key_fn.forget();

    let cb_up = on_dir.clone();
    let keyup_fn = Closure::<dyn Fn(KeyboardEvent)>::new(move |e: KeyboardEvent| {
        if key_to_direction(&e.key()) != Some(Direction::Select) {
            return;
        }
        e.prevent_default();
        match std::mem::replace(&mut *select_key.borrow_mut(), SelectKey::Up) {
            SelectKey::Down(timer) => {
                timer.clear();
                cb_up(Direction::Select);
            }
            // The menu already opened, or a text field spent the press:
            // this release is not a Select.
            SelectKey::LongFired | SelectKey::Up => {}
        }
    });
    let _ = win.add_event_listener_with_callback("keyup", keyup_fn.as_ref().unchecked_ref());
    keyup_fn.forget();

    // Right-click. `contextmenu` rather than `mousedown`: it fires once per
    // click on every platform, and cancelling it is what keeps the browser's
    // own menu from appearing. The Menu key fires it too, with button 0, but
    // that press was already taken as Menu above.
    let cb3 = on_dir;
    let menu_fn = Closure::<dyn Fn(MouseEvent)>::new(move |e: MouseEvent| {
        e.prevent_default();
        if let Some(dir) = mouse_button_to_direction(e.button()) {
            cb3(dir);
        }
    });
    let _ = win.add_event_listener_with_callback("contextmenu", menu_fn.as_ref().unchecked_ref());
    menu_fn.forget();
}
