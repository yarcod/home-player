//! Gamepads read straight from evdev, for moving around the homescreen.
//!
//! Pads come and go on a TV: a Bluetooth pad pairs long after the shell
//! started, sleeps, and comes back as a new node. So /dev/input is looked at
//! again every couple of seconds, and each pad is read on a thread of its own,
//! as a read blocks until that pad sends something: an idle pad must never
//! keep another one waiting.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use home_player_shell_core::input::mapping::{map_gamepad, Dir, GamepadLayout};
use home_player_shell_core::input::pads::{is_press, PadEvent, PadSlots};
use home_player_shell_core::input::{InputEvent, Source};

use crate::input::remote::{event_nodes, unseen, NodeId};
use crate::input::InputSink;

// evdev event types (linux/input-event-codes.h)
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;
const PRESS: i32 = 1;

/// How often to look for pads that appeared.
const RESCAN_EVERY: Duration = Duration::from_secs(2);

/// Which face button confirms: `HOMEPLAYER_GAMEPAD_LAYOUT` (`nintendo`, the
/// default, or `xbox`).
pub fn layout_from_env() -> GamepadLayout {
    GamepadLayout::from_setting(std::env::var("HOMEPLAYER_GAMEPAD_LAYOUT").ok().as_deref())
}

/// Translate a single raw evdev event into a directional Dir, or None.
/// Key events fire on press (value == 1). Hat axes fire on nonzero value.
pub fn classify_evdev(layout: GamepadLayout, ev_type: u16, code: u16, value: i32) -> Option<Dir> {
    match ev_type {
        EV_KEY if value == PRESS => map_gamepad(layout, code, 0, 0),
        EV_ABS if code == ABS_HAT0X => map_gamepad(layout, 0, value, 0),
        EV_ABS if code == ABS_HAT0Y => map_gamepad(layout, 0, 0, value),
        _ => None,
    }
}

/// A device is treated as a gamepad if it advertises BTN_SOUTH.
pub fn is_gamepad(keys: Option<&evdev::AttributeSetRef<evdev::Key>>) -> bool {
    keys.is_some_and(|k| k.contains(evdev::Key::BTN_SOUTH))
}

/// The nodes looked at: being read, or found not to be a pad. A reader that
/// ends hands its node back, so the pad is read again if it is still there or
/// comes back; a node that went away is forgotten.
#[derive(Default)]
pub struct Nodes {
    seen: HashSet<NodeId>,
}

impl Nodes {
    /// The nodes in `present` not looked at yet, now marked as looked at.
    pub fn fresh(&mut self, present: &[NodeId]) -> Vec<NodeId> {
        let fresh = unseen(present, &mut self.seen);
        self.seen.extend(fresh.iter().cloned());
        fresh
    }

    /// Its reader stopped: unplugged, asleep, or a read error.
    pub fn ended(&mut self, node: &NodeId) {
        self.seen.remove(node);
    }
}

/// Where the pads' comings, goings and presses go: the launch screen's
/// check-in. It only watches; the same presses still navigate.
pub trait PadSink: Send + Sync {
    fn emit(&self, event: &PadEvent);
}

/// The pads connected, as player slots.
static PADS: Mutex<Option<PadSlots>> = Mutex::new(None);

fn with_pads<T>(f: impl FnOnce(&mut PadSlots) -> T) -> T {
    f(PADS.lock().unwrap().get_or_insert_with(PadSlots::default))
}

/// The slots of the pads connected now, for a page that has just opened.
pub fn connected_slots() -> Vec<u8> {
    with_pads(|p| p.connected())
}

/// A name for a pad that stays the same when it reconnects on a new node: its
/// Bluetooth address (uniq) if it has one, else where it is plugged in, else
/// the node itself.
pub fn pad_id(uniq: Option<&str>, phys: Option<&str>, node: &std::path::Path) -> String {
    [uniq, phys]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| node.display().to_string())
}

/// Read every gamepad, now and as they connect, and forward directional
/// events, and to `pads` which pad pressed and which are connected. Runs
/// forever in background threads.
pub fn spawn_gamepad_reader(sink: Arc<dyn InputSink>, pads: Arc<dyn PadSink>) {
    let layout = layout_from_env();
    eprintln!("gamepad: {layout:?} layout");
    let nodes: Arc<Mutex<Nodes>> = Arc::default();
    std::thread::spawn(move || loop {
        let fresh = nodes.lock().unwrap().fresh(&event_nodes());
        for node in fresh {
            let Ok(mut dev) = evdev::Device::open(&node.0) else { continue };
            if !is_gamepad(dev.supported_keys()) {
                continue;
            }
            let id = pad_id(dev.unique_name(), dev.physical_path(), &node.0);
            let slot = with_pads(|p| p.connect(&id));
            eprintln!("gamepad: reading {} ({}) as P{slot}", node.0.display(), dev.name().unwrap_or("?"));
            pads.emit(&PadEvent::Connected(connected_slots()));
            let (sink, pads, nodes) = (sink.clone(), pads.clone(), nodes.clone());
            std::thread::spawn(move || {
                while let Ok(events) = dev.fetch_events() {
                    for ev in events {
                        let (kind, code, value) = (ev.event_type().0, ev.code(), ev.value());
                        if is_press(kind, code, value) {
                            pads.emit(&PadEvent::Pressed(slot));
                        }
                        if let Some(dir) = classify_evdev(layout, kind, code, value) {
                            sink.emit(&InputEvent { dir, source: Source::Gamepad });
                        }
                    }
                }
                eprintln!("gamepad: {} went away", node.0.display());
                with_pads(|p| p.disconnect(&id));
                pads.emit(&PadEvent::Connected(connected_slots()));
                nodes.lock().unwrap().ended(&node);
            });
        }
        std::thread::sleep(RESCAN_EVERY);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const N: GamepadLayout = GamepadLayout::Nintendo;
    const X: GamepadLayout = GamepadLayout::Xbox;

    #[test]
    fn nintendo_a_on_the_right_selects_and_b_at_the_bottom_goes_back() {
        // EV_KEY, BTN_EAST (0x131) / BTN_SOUTH (0x130), press
        assert_eq!(classify_evdev(N, 0x01, 0x131, 1), Some(Dir::Select));
        assert_eq!(classify_evdev(N, 0x01, 0x130, 1), Some(Dir::Back));
    }

    #[test]
    fn xbox_bottom_selects_and_right_goes_back() {
        assert_eq!(classify_evdev(X, 0x01, 0x130, 1), Some(Dir::Select));
        assert_eq!(classify_evdev(X, 0x01, 0x131, 1), Some(Dir::Back));
    }

    #[test]
    fn key_release_and_repeat_are_ignored() {
        assert_eq!(classify_evdev(N, 0x01, 0x131, 0), None);
        assert_eq!(classify_evdev(N, 0x01, 0x131, 2), None);
    }

    #[test]
    fn hat_y_up_and_down() {
        assert_eq!(classify_evdev(N, 0x03, 0x11, -1), Some(Dir::Up));
        assert_eq!(classify_evdev(N, 0x03, 0x11, 1), Some(Dir::Down));
    }

    #[test]
    fn hat_x_left_and_right() {
        assert_eq!(classify_evdev(N, 0x03, 0x10, -1), Some(Dir::Left));
        assert_eq!(classify_evdev(N, 0x03, 0x10, 1), Some(Dir::Right));
    }

    #[test]
    fn hat_returning_to_centre_is_nothing() {
        assert_eq!(classify_evdev(N, 0x03, 0x10, 0), None);
        assert_eq!(classify_evdev(N, 0x03, 0x11, 0), None);
    }

    #[test]
    fn unrelated_event_is_none() {
        assert_eq!(classify_evdev(N, 0x02, 0x00, 1), None);
    }

    #[test]
    fn a_device_with_a_south_button_is_a_gamepad() {
        use evdev::{AttributeSet, Key};
        let mut pad = AttributeSet::<Key>::new();
        pad.insert(Key::BTN_SOUTH);
        pad.insert(Key::BTN_EAST);
        assert!(is_gamepad(Some(&pad)));
        let mut keyboard = AttributeSet::<Key>::new();
        keyboard.insert(Key::KEY_ENTER);
        assert!(!is_gamepad(Some(&keyboard)));
        assert!(!is_gamepad(None), "no keys at all: a motion sensor, say");
    }

    fn node(path: &str, ino: u64) -> NodeId {
        (PathBuf::from(path), ino, 0)
    }

    #[test]
    fn a_pad_is_named_by_its_address_then_its_port_then_its_node() {
        let at = std::path::Path::new("/dev/input/event9");
        assert_eq!(pad_id(Some("e4:17:d8:00:11:22"), Some("usb-1/input0"), at), "e4:17:d8:00:11:22");
        assert_eq!(pad_id(Some(""), Some("usb-1/input0"), at), "usb-1/input0");
        assert_eq!(pad_id(None, None, at), "/dev/input/event9");
    }

    #[test]
    fn a_pad_that_connects_later_is_picked_up() {
        let mut nodes = Nodes::default();
        assert_eq!(nodes.fresh(&[node("/dev/input/event3", 1)]), vec![node("/dev/input/event3", 1)]);
        // A Bluetooth pad pairs after start.
        let later = [node("/dev/input/event3", 1), node("/dev/input/event9", 2)];
        assert_eq!(nodes.fresh(&later), vec![node("/dev/input/event9", 2)]);
    }

    #[test]
    fn a_node_being_read_is_never_opened_twice() {
        let mut nodes = Nodes::default();
        let present = [node("/dev/input/event9", 2)];
        assert_eq!(nodes.fresh(&present).len(), 1);
        assert_eq!(nodes.fresh(&present), vec![]);
        assert_eq!(nodes.fresh(&present), vec![]);
    }

    #[test]
    fn a_pad_that_went_away_is_read_again_when_it_comes_back() {
        let mut nodes = Nodes::default();
        let pad = node("/dev/input/event9", 2);
        assert_eq!(nodes.fresh(std::slice::from_ref(&pad)), vec![pad.clone()]);
        // Its reader hit ENODEV: the pad slept or was unplugged.
        nodes.ended(&pad);
        assert_eq!(nodes.fresh(&[]), vec![]);
        // Reconnected: udev makes a new node, often at the same path.
        let back = node("/dev/input/event9", 7);
        assert_eq!(nodes.fresh(std::slice::from_ref(&back)), vec![back]);
    }

    #[test]
    fn a_reader_ending_while_the_node_stays_retries_it() {
        let mut nodes = Nodes::default();
        let pad = node("/dev/input/event9", 2);
        nodes.fresh(std::slice::from_ref(&pad));
        nodes.ended(&pad);
        assert_eq!(nodes.fresh(std::slice::from_ref(&pad)), vec![pad]);
    }
}
