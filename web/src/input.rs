use crate::nav::Direction;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::KeyboardEvent;

/// Parse a `{dir, source}` event object from window.__HOMEPLAYER_INPUT__.
pub fn parse_input_event(evt: &JsValue) -> Option<Direction> {
    let dir = js_sys::Reflect::get(evt, &JsValue::from_str("dir")).ok()?;
    Direction::from_str(&dir.as_string()?)
}

/// Map a browser keyboard key to a direction.
pub fn key_to_direction(key: &str) -> Option<Direction> {
    match key {
        "ArrowUp" => Some(Direction::Up),
        "ArrowDown" => Some(Direction::Down),
        "ArrowLeft" => Some(Direction::Left),
        "ArrowRight" => Some(Direction::Right),
        "Enter" => Some(Direction::Select),
        "Escape" | "Backspace" => Some(Direction::Back),
        "i" | "I" => Some(Direction::Info),
        // Space is the near-universal play/pause; k matches every video site
        // people already have muscle memory for, and MediaPlayPause is what a
        // remote or headset transport key sends.
        " " | "Spacebar" | "k" | "K" | "MediaPlayPause" => Some(Direction::PlayPause),
        _ => None,
    }
}

/// Install the input surface: the global the shell calls, plus a keyboard fallback.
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
    let cb2 = on_dir;
    let key_fn = Closure::<dyn Fn(KeyboardEvent)>::new(move |e: KeyboardEvent| {
        if let Some(dir) = key_to_direction(&e.key()) {
            e.prevent_default();
            cb2(dir);
        }
    });
    let _ = win.add_event_listener_with_callback("keydown", key_fn.as_ref().unchecked_ref());
    key_fn.forget();
}
