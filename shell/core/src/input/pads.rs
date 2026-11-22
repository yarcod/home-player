//! The pads, keyboards and mice the TV sees, as slots (P1, P2, …), and what
//! is pressed on them, so the launch screen can show each one and light the
//! button being pressed: a test that the controller is found and works.
//!
//! Slots are given in the order pads connect. A pad that drops off and comes
//! back (a Bluetooth pad waking) gets its old slot again while nobody else has
//! taken it, so a player keeps their number across a nap.

use std::collections::HashMap;

/// The hat axes (linux/input-event-codes.h).
pub const ABS_HAT0X: u16 = 0x10;
pub const ABS_HAT0Y: u16 = 0x11;

/// The pads connected, by a name that stays the same across reconnects.
#[derive(Debug, Default)]
pub struct PadSlots {
    /// Each pad connected: its slot, and how many of its nodes are read (a
    /// pad can show up as more than one).
    connected: HashMap<String, (u8, u32)>,
    /// Every pad seen, and the slot it had last.
    known: HashMap<String, u8>,
}

impl PadSlots {
    /// `id` connected: its slot.
    pub fn connect(&mut self, id: &str) -> u8 {
        if let Some((slot, nodes)) = self.connected.get_mut(id) {
            *nodes += 1;
            return *slot;
        }
        let taken = |slot: u8| self.connected.values().any(|(s, _)| *s == slot);
        let slot = match self.known.get(id) {
            Some(&slot) if !taken(slot) => slot,
            _ => (1..=u8::MAX).find(|s| !taken(*s)).unwrap_or(u8::MAX),
        };
        self.connected.insert(id.to_string(), (slot, 1));
        self.known.insert(id.to_string(), slot);
        slot
    }

    /// One of `id`'s nodes went away; the pad is gone with its last.
    pub fn disconnect(&mut self, id: &str) {
        if let Some((_, nodes)) = self.connected.get_mut(id) {
            *nodes -= 1;
            if *nodes == 0 {
                self.connected.remove(id);
            }
        }
    }

    /// The slots of the pads connected, lowest first.
    pub fn connected(&self) -> Vec<u8> {
        let mut slots: Vec<u8> = self.connected.values().map(|(s, _)| *s).collect();
        slots.sort_unstable();
        slots
    }
}

/// Which kind of device a slot is counted among: pads are P1, P2, …, and
/// keyboards and mice are numbered among themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    Pad,
    Keyboard,
    Mouse,
}

impl Family {
    pub fn as_str(self) -> &'static str {
        match self {
            Family::Pad => "pad",
            Family::Keyboard => "keyboard",
            Family::Mouse => "mouse",
        }
    }
}

/// What a device looks like, for the picture drawn of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceType {
    Xbox,
    PlayStation,
    Nintendo,
    Generic,
    Keyboard,
    Mouse,
}

impl DeviceType {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceType::Xbox => "xbox",
            DeviceType::PlayStation => "playstation",
            DeviceType::Nintendo => "nintendo",
            DeviceType::Generic => "generic",
            DeviceType::Keyboard => "keyboard",
            DeviceType::Mouse => "mouse",
        }
    }
}

/// A device connected: its family, its slot in it, and what it looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Device {
    pub family: Family,
    pub slot: u8,
    pub kind: DeviceType,
}

/// Something done on a device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Control {
    /// A pad's button, a keyboard's region, or a mouse's button, going down or up.
    Button { name: &'static str, down: bool },
    /// A pad's stick, "lstick" or "rstick", each way from -1 to 1 (y down is
    /// positive), 0 inside the deadzone.
    Stick { name: &'static str, x: f32, y: f32 },
    /// A mouse moved by this much since it was last told.
    Motion { dx: i32, dy: i32 },
}

/// What the web UI hears of the devices.
#[derive(Debug, Clone, PartialEq)]
pub enum PadEvent {
    /// The devices connected now, after one came or went.
    Connected(Vec<Device>),
    /// Something was done on the device `family`:`slot`.
    Input { family: Family, slot: u8, control: Control },
}

/// A stick's coordinate as JSON: at most two decimals, no trailing zeros.
fn coord(v: f32) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

impl PadEvent {
    pub fn to_json(&self) -> String {
        match self {
            PadEvent::Connected(devices) => {
                let list: Vec<String> = devices
                    .iter()
                    .map(|d| format!(r#"{{"id":"{}:{}","type":"{}"}}"#, d.family.as_str(), d.slot, d.kind.as_str()))
                    .collect();
                format!(r#"{{"kind":"connected","devices":[{}]}}"#, list.join(","))
            }
            PadEvent::Input { family, slot, control } => {
                let id = format!("{}:{}", family.as_str(), slot);
                match control {
                    Control::Button { name, down } => {
                        format!(r#"{{"kind":"input","id":"{id}","control":"{name}","down":{down}}}"#)
                    }
                    Control::Stick { name, x, y } => format!(
                        r#"{{"kind":"input","id":"{id}","control":"{name}","x":{},"y":{}}}"#,
                        coord(*x),
                        coord(*y)
                    ),
                    Control::Motion { dx, dy } => {
                        format!(r#"{{"kind":"input","id":"{id}","control":"motion","dx":{dx},"dy":{dy}}}"#)
                    }
                }
            }
        }
    }
}

/// Whether `event` goes to the page: devices coming and going always; what
/// is done on them only while the launch screen is watching (`watching`) and
/// no stream is live, so steering the homescreen or a film with a pad doesn't
/// run a script in the page at every stick move.
pub fn event_wanted(event: &PadEvent, watching: bool, live: bool) -> bool {
    match event {
        PadEvent::Connected(_) => true,
        PadEvent::Input { .. } => watching && !live,
    }
}

/// The JS that hands a pad event to the web UI's `window.__HOMEPLAYER_PAD__`.
pub fn pad_js_call(event: &PadEvent) -> String {
    format!("window.__HOMEPLAYER_PAD__ && window.__HOMEPLAYER_PAD__({});", event.to_json())
}

/// What a pad looks like, by its maker, else by its name. 8BitDo pads are
/// laid out as Nintendo's are.
pub fn pad_type(vendor: u16, _product: u16, name: &str) -> DeviceType {
    match vendor {
        0x045e => return DeviceType::Xbox,
        0x054c => return DeviceType::PlayStation,
        0x057e | 0x2dc8 => return DeviceType::Nintendo,
        _ => {}
    }
    let name = name.to_lowercase();
    if name.contains("xbox") || name.contains("x-box") {
        DeviceType::Xbox
    } else if ["dualsense", "dualshock", "playstation"].iter().any(|n| name.contains(n)) {
        DeviceType::PlayStation
    } else if name.contains("pro controller") || name.contains("joy-con") {
        DeviceType::Nintendo
    } else {
        DeviceType::Generic
    }
}

/// A pad's button, named by where it is (the kernel names them so too).
pub fn pad_button(code: u16) -> Option<&'static str> {
    Some(match code {
        0x130 => "south",
        0x131 => "east",
        0x133 => "north",
        0x134 => "west",
        0x136 => "l1",
        0x137 => "r1",
        0x138 => "l2",
        0x139 => "r2",
        0x13a => "select",
        0x13b => "start",
        0x13c => "home",
        0x13d => "l3",
        0x13e => "r3",
        _ => return None,
    })
}

/// The D-pad, as a hat axis: the way pushed goes down and the other way up;
/// back in the middle lets both go.
pub fn hat(axis: u16, value: i32) -> [(&'static str, bool); 2] {
    let (minus, plus) = if axis == ABS_HAT0X { ("left", "right") } else { ("up", "down") };
    [(minus, value < 0), (plus, value > 0)]
}

/// The part of a keyboard a key is in. Not every keyboard says which keys it
/// has, so the region is all that is shown.
pub fn key_region(code: u16) -> Option<&'static str> {
    Some(match code {
        16..=25 | 30..=38 | 44..=50 | 26 | 27 | 39 | 40 | 41 | 43 | 51..=53 | 86 => "letters",
        2..=13 | 55 | 69 | 71..=83 | 98 => "numbers",
        1 | 59..=68 | 87 | 88 => "function",
        102..=111 => "navigation",
        15 | 29 | 42 | 54 | 56 | 58 | 97 | 100 | 125 | 126 => "modifiers",
        57 => "space",
        14 | 28 | 96 => "enter",
        _ => return None,
    })
}

/// A mouse's button.
pub fn mouse_button(code: u16) -> Option<&'static str> {
    Some(match code {
        0x110 => "left",
        0x111 => "right",
        0x112 => "middle",
        0x113 | 0x114 => "side",
        _ => return None,
    })
}

/// How far a stick at rest may drift and still be in the middle.
pub const DEADZONE: f32 = 0.2;

/// An axis reading as -1..1 across its range, 0 inside the deadzone.
pub fn stick(value: i32, min: i32, max: i32) -> f32 {
    if max <= min {
        return 0.0;
    }
    let mid = (min as f32 + max as f32) / 2.0;
    let half = (max as f32 - min as f32) / 2.0;
    let v = ((value as f32 - mid) / half).clamp(-1.0, 1.0);
    if v.abs() < DEADZONE { 0.0 } else { v }
}

/// The air-mouse remote (ZhenYe BLE, its USB dongle 1915:1001): it is for
/// moving around the homescreen, not for playing, so it is never shown.
pub fn is_homescreen_remote(vendor: u16, product: u16) -> bool {
    (vendor, product) == (0x1915, 0x1001)
}

/// A keyboard to type on, not a device with a few keys (a power button, a
/// headset's volume): it has the letters and a space bar.
pub fn is_keyboard(keys: &[u16]) -> bool {
    let letters = (16..=25).chain(30..=38).chain(44..=50);
    keys.contains(&57) && letters.into_iter().all(|k| keys.contains(&k))
}

/// A mouse: a left button and motion both ways.
pub fn is_mouse(keys: &[u16], rel: &[u16]) -> bool {
    const BTN_LEFT: u16 = 0x110;
    const REL_X: u16 = 0x00;
    const REL_Y: u16 = 0x01;
    keys.contains(&BTN_LEFT) && rel.contains(&REL_X) && rel.contains(&REL_Y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_follow_the_order_pads_connect_in() {
        let mut pads = PadSlots::default();
        assert_eq!(pads.connect("aa:bb"), 1);
        assert_eq!(pads.connect("cc:dd"), 2);
        assert_eq!(pads.connected(), vec![1, 2]);
    }

    #[test]
    fn a_pad_that_comes_back_keeps_its_slot() {
        let mut pads = PadSlots::default();
        pads.connect("aa:bb");
        pads.connect("cc:dd");
        pads.disconnect("aa:bb");
        assert_eq!(pads.connected(), vec![2]);
        assert_eq!(pads.connect("aa:bb"), 1);
        assert_eq!(pads.connected(), vec![1, 2]);
    }

    #[test]
    fn a_new_pad_takes_the_lowest_free_slot() {
        let mut pads = PadSlots::default();
        pads.connect("aa:bb");
        pads.connect("cc:dd");
        pads.disconnect("aa:bb");
        assert_eq!(pads.connect("ee:ff"), 1);
        // The first pad back finds its slot taken, and takes the next free one.
        assert_eq!(pads.connect("aa:bb"), 3);
    }

    #[test]
    fn a_pad_read_on_two_nodes_is_one_pad_until_both_go() {
        let mut pads = PadSlots::default();
        assert_eq!(pads.connect("aa:bb"), 1);
        assert_eq!(pads.connect("aa:bb"), 1);
        pads.disconnect("aa:bb");
        assert_eq!(pads.connected(), vec![1]);
        pads.disconnect("aa:bb");
        assert_eq!(pads.connected(), Vec::<u8>::new());
        pads.disconnect("never-seen");
    }

    #[test]
    fn vendors_name_the_pad() {
        assert_eq!(pad_type(0x045e, 0x028e, "Microsoft X-Box 360 pad"), DeviceType::Xbox);
        assert_eq!(pad_type(0x2dc8, 0x6002, "8BitDo SN30 Pro+"), DeviceType::Nintendo);
        assert_eq!(pad_type(0x054c, 0x0ce6, "DualSense Wireless Controller"), DeviceType::PlayStation);
        assert_eq!(pad_type(0x057e, 0x2009, "Pro Controller"), DeviceType::Nintendo);
        assert_eq!(pad_type(0x1234, 0x5678, "Generic"), DeviceType::Generic);
        assert_eq!(pad_type(0x1234, 0x5678, "Some Xbox Controller"), DeviceType::Xbox, "by name");
    }

    #[test]
    fn buttons_are_named_by_place() {
        assert_eq!(pad_button(0x130), Some("south"));
        assert_eq!(pad_button(0x131), Some("east"));
        assert_eq!(pad_button(0x133), Some("north"));
        assert_eq!(pad_button(0x134), Some("west"));
        assert_eq!(pad_button(0x136), Some("l1"));
        assert_eq!(pad_button(0x139), Some("r2"));
        assert_eq!(pad_button(0x13a), Some("select"));
        assert_eq!(pad_button(0x13b), Some("start"));
        assert_eq!(pad_button(0x13c), Some("home"));
        assert_eq!(pad_button(0x13e), Some("r3"));
        assert_eq!(pad_button(0x2ff), None);
    }

    #[test]
    fn hat_pushes_one_way_and_lets_go_both() {
        assert_eq!(hat(ABS_HAT0X, -1), [("left", true), ("right", false)]);
        assert_eq!(hat(ABS_HAT0X, 1), [("left", false), ("right", true)]);
        assert_eq!(hat(ABS_HAT0X, 0), [("left", false), ("right", false)]);
        assert_eq!(hat(ABS_HAT0Y, -1), [("up", true), ("down", false)]);
        assert_eq!(hat(ABS_HAT0Y, 0), [("up", false), ("down", false)]);
    }

    #[test]
    fn keys_fall_in_regions() {
        assert_eq!(key_region(30), Some("letters"), "A");
        assert_eq!(key_region(16), Some("letters"), "Q");
        assert_eq!(key_region(50), Some("letters"), "M");
        assert_eq!(key_region(3), Some("numbers"), "2");
        assert_eq!(key_region(79), Some("numbers"), "keypad 1");
        assert_eq!(key_region(63), Some("function"), "F5");
        assert_eq!(key_region(88), Some("function"), "F12");
        assert_eq!(key_region(1), Some("function"), "Esc");
        assert_eq!(key_region(103), Some("navigation"), "Up");
        assert_eq!(key_region(111), Some("navigation"), "Delete");
        assert_eq!(key_region(125), Some("modifiers"), "Meta");
        assert_eq!(key_region(42), Some("modifiers"), "Shift");
        assert_eq!(key_region(15), Some("modifiers"), "Tab");
        assert_eq!(key_region(57), Some("space"));
        assert_eq!(key_region(28), Some("enter"));
        assert_eq!(key_region(14), Some("enter"), "Backspace");
        assert_eq!(key_region(115), None, "volume up");
    }

    #[test]
    fn buttons_and_headsets_are_not_keyboards() {
        assert!(!is_keyboard(&[116]), "a power button");
        assert!(!is_keyboard(&[115, 114, 113]), "a headset's volume and mute");
        let mut full: Vec<u16> = (16..=25).chain(30..=38).chain(44..=50).collect();
        full.push(57);
        assert!(is_keyboard(&full));
    }

    #[test]
    fn a_mouse_has_a_left_button_and_moves_both_ways() {
        assert!(is_mouse(&[0x110, 0x111], &[0x00, 0x01]));
        assert!(!is_mouse(&[0x110], &[0x08]), "a wheel only");
        assert!(!is_mouse(&[], &[0x00, 0x01]), "no buttons");
    }

    #[test]
    fn mouse_buttons_are_named() {
        assert_eq!(mouse_button(0x110), Some("left"));
        assert_eq!(mouse_button(0x111), Some("right"));
        assert_eq!(mouse_button(0x112), Some("middle"));
        assert_eq!(mouse_button(0x113), Some("side"));
        assert_eq!(mouse_button(0x114), Some("side"));
        assert_eq!(mouse_button(0x130), None);
    }

    #[test]
    fn stick_inside_deadzone_is_centred() {
        assert_eq!(stick(1000, -32768, 32767), 0.0);
        assert_eq!(stick(32767, -32768, 32767), 1.0);
        assert_eq!(stick(-32768, -32768, 32767), -1.0);
        assert!((stick(16384, -32768, 32767) - 0.5).abs() < 0.01);
        assert_eq!(stick(128, 0, 255), 0.0, "an unsigned axis at rest");
        assert_eq!(stick(255, 0, 255), 1.0);
        assert_eq!(stick(5, 5, 5), 0.0, "an axis with no range");
    }

    #[test]
    fn the_homescreen_remote_is_known() {
        assert!(is_homescreen_remote(0x1915, 0x1001));
        assert!(!is_homescreen_remote(0x046d, 0xc545));
    }

    #[test]
    fn events_serialise_exactly() {
        let devices = vec![
            Device { family: Family::Pad, slot: 1, kind: DeviceType::Xbox },
            Device { family: Family::Keyboard, slot: 1, kind: DeviceType::Keyboard },
        ];
        assert_eq!(
            PadEvent::Connected(devices).to_json(),
            r#"{"kind":"connected","devices":[{"id":"pad:1","type":"xbox"},{"id":"keyboard:1","type":"keyboard"}]}"#
        );
        assert_eq!(PadEvent::Connected(vec![]).to_json(), r#"{"kind":"connected","devices":[]}"#);
        let input = |control| PadEvent::Input { family: Family::Pad, slot: 1, control };
        assert_eq!(
            input(Control::Button { name: "south", down: true }).to_json(),
            r#"{"kind":"input","id":"pad:1","control":"south","down":true}"#
        );
        assert_eq!(
            input(Control::Stick { name: "lstick", x: 0.42, y: -1.0 }).to_json(),
            r#"{"kind":"input","id":"pad:1","control":"lstick","x":0.42,"y":-1}"#
        );
        assert_eq!(
            PadEvent::Input { family: Family::Mouse, slot: 1, control: Control::Motion { dx: 3, dy: -1 } }.to_json(),
            r#"{"kind":"input","id":"mouse:1","control":"motion","dx":3,"dy":-1}"#
        );
        assert_eq!(
            pad_js_call(&PadEvent::Connected(vec![])),
            r#"window.__HOMEPLAYER_PAD__ && window.__HOMEPLAYER_PAD__({"kind":"connected","devices":[]});"#
        );
    }
    #[test]
    fn controls_reach_the_page_only_while_the_launch_screen_watches() {
        let input = PadEvent::Input { family: Family::Pad, slot: 1, control: Control::Button { name: "south", down: true } };
        let connected = PadEvent::Connected(vec![]);
        assert!(event_wanted(&input, true, false));
        assert!(!event_wanted(&input, false, false), "browsing or a film: the page is left alone");
        assert!(!event_wanted(&input, true, true), "a stream is live");
        assert!(event_wanted(&connected, false, false), "comings and goings are always told");
        assert!(event_wanted(&connected, false, true));
    }
}
