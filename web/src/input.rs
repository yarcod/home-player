use crate::nav::Direction;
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
pub fn key_to_direction(key: &str) -> Option<Direction> {
    match key {
        "ArrowUp" => Some(Direction::Up),
        "ArrowDown" => Some(Direction::Down),
        "ArrowLeft" => Some(Direction::Left),
        "ArrowRight" => Some(Direction::Right),
        "Enter" => Some(Direction::Select),
        // The remote's Back is AC Back (BrowserBack); Escape and Backspace are
        // the keyboard's.
        "Escape" | "Backspace" | "BrowserBack" | "GoBack" => Some(Direction::Back),
        // The remote's house key is AC Home (BrowserHome). The keyboard's Home
        // key stays out of it: it means "start of line", not "homescreen".
        "BrowserHome" | "GoHome" => Some(Direction::Home),
        // The remote's menu (≡) key is the keyboard Menu key, which is the
        // closest thing it has to "tell me more about this".
        "i" | "I" | "ContextMenu" => Some(Direction::Info),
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

/// Map a mouse button (`MouseEvent.button`) that means something other than
/// pointing to a direction.
///
/// On an air mouse remote the Back key is, more often than not, wired as the
/// right mouse button, so right-click is Back here. Nothing in the UI uses a
/// context menu, so nothing is lost. Left (0) is the pointer's own click, and
/// the side Back button (3) already goes through session history, which
/// `history.rs` turns into Back.
pub fn mouse_button_to_direction(button: i16) -> Option<Direction> {
    match button {
        2 => Some(Direction::Back),
        _ => None,
    }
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
    let cb2 = on_dir.clone();
    let key_fn = Closure::<dyn Fn(KeyboardEvent)>::new(move |e: KeyboardEvent| {
        if let Some(dir) = key_to_direction(&e.key()) {
            // Also stops BrowserBack navigating and the Menu key opening a
            // context menu on top of the one press we act on.
            e.prevent_default();
            cb2(dir);
        }
    });
    let _ = win.add_event_listener_with_callback("keydown", key_fn.as_ref().unchecked_ref());
    key_fn.forget();

    // Right-click. `contextmenu` rather than `mousedown`: it fires once per
    // click on every platform, and cancelling it is what keeps the browser's
    // own menu from appearing. The Menu key fires it too, with button 0, but
    // that press was already taken as Info above.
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
