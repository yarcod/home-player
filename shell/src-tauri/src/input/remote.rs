//! A keyboard-like remote (a 2.4 GHz air mouse, a TV-box remote) read straight
//! from evdev, for the few keys that need the shell.
//!
//! Such a remote is a USB keyboard + mouse, so while the kiosk has focus most
//! of its keys reach the web UI as ordinary key and mouse events and need
//! nothing from here. The keys read here are the ones that must also work
//! while something else is in front (Home, Menu, Power), and the volume keys,
//! which drive the receiver over the network rather than the box's own sound.
//! The desktop must be told to leave those alone; see `shell/README.md`.

use std::collections::HashSet;
use std::os::fd::{AsRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use home_player_shell_core::input::mapping::{map_remote_key, RemoteKey, KEY_POWER};

const EV_KEY: u16 = 0x01;
const RELEASE: i32 = 0;
const PRESS: i32 = 1;
const REPEAT: i32 = 2;
/// What the box's ACPI power buttons send on every resume, whatever woke it:
/// Wake-on-LAN and the night's timer as much as a hand. It is no person.
const KEY_WAKEUP: u16 = 143;

/// What the reader reports, in order, for one raw event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteEvent {
    /// Any key or button going down: a person is at the box. Comes before the
    /// key's own event, so its handler knows whether the TV was off.
    Person,
    Key(RemoteKey),
    /// Power came back up, which tells a tap from a hold.
    PowerReleased,
}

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

/// Everything one raw event means, in the order to act on it.
pub fn remote_events(ev_type: u16, code: u16, value: i32) -> Vec<RemoteEvent> {
    let mut out = Vec::new();
    if ev_type != EV_KEY {
        return out;
    }
    // Every key, not only the ones mapped here: an arrow or OK says a person
    // is there as well as Power does. Auto-repeat is the same person.
    if value == PRESS && code != KEY_WAKEUP {
        out.push(RemoteEvent::Person);
    }
    if let Some(key) = classify_evdev(ev_type, code, value) {
        out.push(RemoteEvent::Key(key));
    }
    if code == KEY_POWER && value == RELEASE {
        out.push(RemoteEvent::PowerReleased);
    }
    out
}

/// How often to look for remotes that appeared. The remote's dongle is
/// re-plugged on every resume (terranse living-room.nix), which ends the
/// reader on its old device; this is how soon the new one is read.
const RESCAN_EVERY: Duration = Duration::from_secs(2);

/// A device node, told apart from a later one at the same path: a re-plugged
/// device often gets its old eventN back, but udev makes a new node for it.
pub type NodeId = (PathBuf, u64, i64);

fn node_id(path: &Path) -> Option<NodeId> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some((path.to_path_buf(), meta.ino(), meta.ctime_nsec() + meta.ctime() * 1_000_000_000))
}

pub(crate) fn event_nodes() -> Vec<NodeId> {
    let Ok(dir) = std::fs::read_dir("/dev/input") else { return Vec::new() };
    dir.filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
        .filter_map(|e| node_id(&e.path()))
        .collect()
}

/// The nodes in `present` not yet looked at, and `seen` trimmed to what is
/// still there, so it does not grow with every re-plug.
pub fn unseen(present: &[NodeId], seen: &mut HashSet<NodeId>) -> Vec<NodeId> {
    seen.retain(|n| present.contains(n));
    present.iter().filter(|n| !seen.contains(*n)).cloned().collect()
}

const BUS_USB: u16 = 0x03;
const BUS_BLUETOOTH: u16 = 0x05;
const EVIOCGRAB: u64 = 0x4004_4590;

/// Whether a device can be taken from the desktop while the TV is off: what a
/// person holds, not the box's own power buttons.
pub fn holdable(bus: u16) -> bool {
    bus == BUS_USB || bus == BUS_BLUETOOTH
}

struct Held {
    wanted: bool,
    devices: Vec<(NodeId, RawFd)>,
}

static HELD: Mutex<Held> = Mutex::new(Held { wanted: false, devices: Vec::new() });

fn grab(fd: RawFd, on: bool) {
    // SAFETY: fd stays open while it is in HELD: a reader takes it out, under
    // the same lock, before closing it. EVIOCGRAB reads only the integer.
    if unsafe { libc::ioctl(fd, EVIOCGRAB as _, libc::c_int::from(on)) } != 0 {
        eprintln!("EVIOCGRAB({on}): {}", std::io::Error::last_os_error());
    }
}

/// Take the remote's devices from the desktop, so their keys and motion reach
/// only the readers here, or give them back.
pub fn hold_keys(wanted: bool) {
    let mut held = HELD.lock().unwrap();
    if held.wanted == wanted {
        return;
    }
    held.wanted = wanted;
    for (_, fd) in &held.devices {
        grab(*fd, wanted);
    }
}

fn start_holding(node: &NodeId, fd: RawFd) {
    let mut held = HELD.lock().unwrap();
    held.devices.push((node.clone(), fd));
    if held.wanted {
        grab(fd, true);
    }
}

fn stop_holding(node: &NodeId) {
    HELD.lock().unwrap().devices.retain(|(n, _)| n != node);
}

/// Watch every device that has one of the keys, one thread each, as a read
/// blocks until that device sends something, and pick up remotes that are
/// plugged in later. Gamepads are left to the gamepad reader.
pub fn spawn_remote_reader(on_events: Arc<dyn Fn(&[RemoteEvent]) + Send + Sync>) {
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
    let is_remote = move |d: &evdev::Device| {
        d.supported_keys().map_or(false, |k| {
            wanted.iter().any(|w| k.contains(*w)) && !k.contains(Key::BTN_SOUTH)
        })
    };
    // Nodes looked at: being read, or not a remote. A reader that ends takes
    // its node out, so the same device is read again if it comes back.
    let seen: Arc<Mutex<HashSet<NodeId>>> = Arc::default();
    std::thread::spawn(move || loop {
        let fresh = unseen(&event_nodes(), &mut seen.lock().unwrap());
        for node in fresh {
            seen.lock().unwrap().insert(node.clone());
            let Ok(mut dev) = evdev::Device::open(&node.0) else { continue };
            if !is_remote(&dev) {
                continue;
            }
            let (on_events, seen) = (on_events.clone(), seen.clone());
            let holds = holdable(dev.input_id().bus_type().0);
            if holds {
                start_holding(&node, dev.as_raw_fd());
            }
            std::thread::spawn(move || {
                while let Ok(events) = dev.fetch_events() {
                    for ev in events {
                        let events = remote_events(ev.event_type().0, ev.code(), ev.value());
                        if !events.is_empty() {
                            on_events(&events);
                        }
                    }
                }
                if holds {
                    stop_holding(&node);
                }
                // Unplugged (or the receiver went to sleep): look for it again.
                seen.lock().unwrap().remove(&node);
            });
        }
        std::thread::sleep(RESCAN_EVERY);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_voice_key_acts_on_press_only() {
        assert_eq!(classify_evdev(0x01, 582, 1), Some(RemoteKey::Voice));
        assert_eq!(classify_evdev(0x01, 582, 0), None);
        assert_eq!(classify_evdev(0x01, 582, 2), None);
    }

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
    fn any_key_going_down_is_a_person_first() {
        // KEY_UP: not the shell's key, but a person pressed it.
        assert_eq!(remote_events(0x01, 103, 1), vec![RemoteEvent::Person]);
        assert_eq!(
            remote_events(0x01, 116, 1),
            vec![RemoteEvent::Person, RemoteEvent::Key(RemoteKey::Power)]
        );
        // BTN_LEFT, from the air mouse.
        assert_eq!(remote_events(0x01, 272, 1), vec![RemoteEvent::Person]);
    }

    #[test]
    fn the_wake_itself_is_no_person() {
        // Seen on the HTPC: both ACPI Power Button devices send KEY_WAKEUP
        // down and up on a Wake-on-LAN resume, and the TV came on for it.
        assert_eq!(remote_events(0x01, 143, 1), vec![]);
        assert_eq!(remote_events(0x01, 143, 0), vec![]);
    }

    #[test]
    fn letting_go_of_power_is_reported() {
        assert_eq!(remote_events(0x01, 116, 0), vec![RemoteEvent::PowerReleased]);
        assert_eq!(remote_events(0x01, 172, 0), vec![]);
    }

    #[test]
    fn a_held_key_is_not_a_new_person() {
        assert_eq!(remote_events(0x01, 115, 2), vec![RemoteEvent::Key(RemoteKey::VolumeUp)]);
        assert_eq!(remote_events(0x01, 116, 2), vec![]);
        assert_eq!(remote_events(0x01, 103, 2), vec![]);
    }

    #[test]
    fn motion_is_not_a_person() {
        // EV_REL: an air mouse lying on the table can drift.
        assert_eq!(remote_events(0x02, 0, 1), vec![]);
        assert_eq!(remote_events(0x00, 0, 0), vec![]);
    }

    #[test]
    fn a_replugged_device_is_read_again() {
        let node = |path: &str, ino| (PathBuf::from(path), ino, 0);
        let mut seen = HashSet::new();
        let first = vec![node("/dev/input/event5", 10), node("/dev/input/event6", 11)];
        assert_eq!(unseen(&first, &mut seen), first);
        seen.extend(first.iter().cloned());
        assert_eq!(unseen(&first, &mut seen), vec![]);
        // Same path, new node: udev made it for the re-plugged dongle.
        let again = vec![node("/dev/input/event5", 20), node("/dev/input/event6", 11)];
        assert_eq!(unseen(&again, &mut seen), vec![node("/dev/input/event5", 20)]);
        assert!(!seen.contains(&node("/dev/input/event5", 10)), "gone nodes are forgotten");
    }

    #[test]
    fn only_devices_a_person_holds_are_taken_from_the_desktop() {
        assert!(holdable(0x03), "USB: the remote's dongle");
        assert!(holdable(0x05), "Bluetooth");
        assert!(!holdable(0x19), "the box's own ACPI power buttons");
        assert!(!holdable(0x06), "virtual devices");
    }

    #[test]
    fn non_key_events_are_ignored() {
        assert_eq!(classify_evdev(0x02, 0, 1), None);
    }
}
