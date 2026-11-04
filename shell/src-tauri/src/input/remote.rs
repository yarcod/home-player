//! The Home key of a keyboard-like remote (a 2.4 GHz air mouse, a TV-box
//! remote), read straight from evdev.
//!
//! Such a remote is a USB keyboard + mouse, so while the kiosk has focus its
//! keys reach the web UI as ordinary key and mouse events and need nothing
//! from here. Home is the exception: after "Desktop" has minimised the kiosk,
//! the webview hears nothing, and Home is the way back. Reading it here as
//! well means it arrives twice while the kiosk has focus, which is harmless —
//! going home is idempotent.

use std::sync::Arc;

use home_player_shell_core::input::mapping::{map_remote_key, Dir};
use home_player_shell_core::input::{InputEvent, Source};

use crate::input::InputSink;

const EV_KEY: u16 = 0x01;

/// Translate one raw evdev event into a Dir, on press only (value == 1).
/// Auto-repeat (2) is ignored: holding Home should not go home repeatedly.
pub fn classify_evdev(ev_type: u16, code: u16, value: i32) -> Option<Dir> {
    match ev_type {
        EV_KEY if value == 1 => map_remote_key(code),
        _ => None,
    }
}

/// Watch every device that has a Home key, one thread each, as a read blocks
/// until that device sends something. Gamepads are left to the gamepad reader.
pub fn spawn_remote_reader(sink: Arc<dyn InputSink>) {
    let devices = evdev::enumerate().map(|(_path, dev)| dev).filter(|d| {
        d.supported_keys().map_or(false, |k| {
            k.contains(evdev::Key::KEY_HOMEPAGE) && !k.contains(evdev::Key::BTN_SOUTH)
        })
    });
    for mut dev in devices {
        let sink = sink.clone();
        std::thread::spawn(move || loop {
            match dev.fetch_events() {
                Ok(events) => {
                    for ev in events {
                        if let Some(dir) = classify_evdev(ev.event_type().0, ev.code(), ev.value()) {
                            sink.emit(&InputEvent { dir, source: Source::Key });
                        }
                    }
                }
                // Unplugged (or the receiver went to sleep): nothing more to read.
                Err(_) => return,
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_press_is_home() {
        assert_eq!(classify_evdev(0x01, 172, 1), Some(Dir::Home));
    }

    #[test]
    fn home_release_and_repeat_are_ignored() {
        assert_eq!(classify_evdev(0x01, 172, 0), None);
        assert_eq!(classify_evdev(0x01, 172, 2), None);
    }

    #[test]
    fn other_keys_are_left_to_the_webview() {
        // KEY_ENTER, KEY_BACK (158)
        assert_eq!(classify_evdev(0x01, 28, 1), None);
        assert_eq!(classify_evdev(0x01, 158, 1), None);
    }
}
