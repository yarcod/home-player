//! A keyboard-like remote (a 2.4 GHz air mouse, a TV-box remote) read straight
//! from evdev, for the few keys that need the shell.
//!
//! Such a remote is a USB keyboard + mouse, so while the kiosk has focus most
//! of its keys reach the web UI as ordinary key and mouse events and need
//! nothing from here. The keys read here are the ones that must also work
//! while something else is in front (Home, Menu, Power), and the volume keys,
//! which drive the receiver over the network rather than the box's own sound.
//! The desktop must be told to leave those alone; see `shell/README.md`.

use std::sync::Arc;

use home_player_shell_core::input::mapping::{map_remote_key, RemoteKey};

const EV_KEY: u16 = 0x01;
const PRESS: i32 = 1;
const REPEAT: i32 = 2;

/// Translate one raw evdev event into a remote key: on press, and on
/// auto-repeat for the keys that repeat.
pub fn classify_evdev(ev_type: u16, code: u16, value: i32) -> Option<RemoteKey> {
    if ev_type != EV_KEY {
        return None;
    }
    let key = map_remote_key(code)?;
    match value {
        PRESS => Some(key),
        REPEAT if key.repeats() => Some(key),
        _ => None,
    }
}

/// Watch every device that has one of the keys, one thread each, as a read
/// blocks until that device sends something. Gamepads are left to the gamepad
/// reader.
pub fn spawn_remote_reader(on_key: Arc<dyn Fn(RemoteKey) + Send + Sync>) {
    use evdev::Key;
    let wanted = [
        Key::KEY_HOMEPAGE,
        Key::KEY_POWER,
        Key::KEY_COMPOSE,
        Key::KEY_MENU,
        Key::KEY_VOLUMEUP,
        Key::KEY_VOLUMEDOWN,
        Key::KEY_MUTE,
        Key::BTN_RIGHT,
    ];
    let devices = evdev::enumerate().map(|(_path, dev)| dev).filter(move |d| {
        d.supported_keys().map_or(false, |k| {
            wanted.iter().any(|w| k.contains(*w)) && !k.contains(Key::BTN_SOUTH)
        })
    });
    for mut dev in devices {
        let on_key = on_key.clone();
        std::thread::spawn(move || loop {
            match dev.fetch_events() {
                Ok(events) => {
                    for ev in events {
                        if let Some(key) = classify_evdev(ev.event_type().0, ev.code(), ev.value()) {
                            on_key(key);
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
    fn presses_are_read() {
        assert_eq!(classify_evdev(0x01, 172, 1), Some(RemoteKey::Home));
        assert_eq!(classify_evdev(0x01, 116, 1), Some(RemoteKey::Power));
        assert_eq!(classify_evdev(0x01, 127, 1), Some(RemoteKey::Menu));
        assert_eq!(classify_evdev(0x01, 115, 1), Some(RemoteKey::VolumeUp));
        assert_eq!(classify_evdev(0x01, 273, 1), Some(RemoteKey::RightClick));
    }

    #[test]
    fn releases_are_ignored() {
        assert_eq!(classify_evdev(0x01, 172, 0), None);
        assert_eq!(classify_evdev(0x01, 115, 0), None);
    }

    #[test]
    fn only_volume_follows_a_held_key() {
        assert_eq!(classify_evdev(0x01, 115, 2), Some(RemoteKey::VolumeUp));
        assert_eq!(classify_evdev(0x01, 114, 2), Some(RemoteKey::VolumeDown));
        assert_eq!(classify_evdev(0x01, 113, 2), None);
        assert_eq!(classify_evdev(0x01, 116, 2), None);
        assert_eq!(classify_evdev(0x01, 172, 2), None);
    }

    #[test]
    fn other_keys_are_left_to_the_webview() {
        // KEY_ENTER, KEY_BACK, KEY_BACKSPACE
        assert_eq!(classify_evdev(0x01, 28, 1), None);
        assert_eq!(classify_evdev(0x01, 158, 1), None);
        assert_eq!(classify_evdev(0x01, 14, 1), None);
    }

    #[test]
    fn non_key_events_are_ignored() {
        assert_eq!(classify_evdev(0x02, 0, 1), None);
    }
}
