use std::sync::Arc;

use home_player_shell_core::input::mapping::{map_gamepad, Dir};
use home_player_shell_core::input::{InputEvent, Source};

use crate::input::InputSink;

// evdev event types (linux/input-event-codes.h)
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;

/// Translate a single raw evdev event into a directional Dir, or None.
/// Key events fire on press (value == 1). Hat axes fire on nonzero value.
pub fn classify_evdev(ev_type: u16, code: u16, value: i32) -> Option<Dir> {
    match ev_type {
        EV_KEY if value == 1 => map_gamepad(code, 0, 0),
        EV_ABS if code == ABS_HAT0X => map_gamepad(0, value, 0),
        EV_ABS if code == ABS_HAT0Y => map_gamepad(0, 0, value),
        _ => None,
    }
}

/// Open all gamepad-like evdev devices and forward directional events.
/// A device is treated as a gamepad if it advertises BTN_SOUTH (0x130).
/// Runs forever in a background thread.
pub fn spawn_gamepad_reader(sink: Arc<dyn InputSink>) {
    std::thread::spawn(move || {
        let mut devices: Vec<evdev::Device> = evdev::enumerate()
            .map(|(_path, dev)| dev)
            .filter(|d| {
                d.supported_keys()
                    .map_or(false, |k| k.contains(evdev::Key::BTN_SOUTH))
            })
            .collect();
        loop {
            for dev in &mut devices {
                if let Ok(events) = dev.fetch_events() {
                    for ev in events {
                        if let Some(dir) = classify_evdev(
                            ev.event_type().0,
                            ev.code(),
                            ev.value(),
                        ) {
                            sink.emit(&InputEvent { dir, source: Source::Gamepad });
                        }
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_press_select() {
        // EV_KEY, BTN_SOUTH (0x130), press
        assert_eq!(classify_evdev(0x01, 0x130, 1), Some(Dir::Select));
    }

    #[test]
    fn key_release_is_ignored() {
        assert_eq!(classify_evdev(0x01, 0x130, 0), None);
    }

    #[test]
    fn hat_y_up_and_down() {
        assert_eq!(classify_evdev(0x03, 0x11, -1), Some(Dir::Up));
        assert_eq!(classify_evdev(0x03, 0x11, 1), Some(Dir::Down));
    }

    #[test]
    fn hat_x_left_and_right() {
        assert_eq!(classify_evdev(0x03, 0x10, -1), Some(Dir::Left));
        assert_eq!(classify_evdev(0x03, 0x10, 1), Some(Dir::Right));
    }

    #[test]
    fn unrelated_event_is_none() {
        assert_eq!(classify_evdev(0x02, 0x00, 1), None);
    }
}
