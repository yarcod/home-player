//! Gamepads read straight from evdev, for moving around the homescreen, and
//! the pads, keyboards and mice watched for the launch screen's controller
//! test.
//!
//! Devices come and go on a TV: a Bluetooth pad pairs long after the shell
//! started, sleeps, and comes back as a new node. So /dev/input is looked at
//! again every couple of seconds, and each device is read on a thread of its
//! own, as a read blocks until that device sends something: an idle device
//! must never keep another one waiting.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use home_player_shell_core::input::mapping::{map_gamepad, Dir, GamepadLayout};
use home_player_shell_core::input::pads::{
    hat, is_homescreen_remote, is_keyboard, is_mouse, key_region, mouse_button, pad_button, pad_type, stick, Control,
    Device, DeviceType, Family, PadEvent, PadSlots, ABS_HAT0X, ABS_HAT0Y,
};
use home_player_shell_core::input::{InputEvent, Source};

use crate::input::remote::{event_nodes, unseen, NodeId};
use crate::input::InputSink;

// evdev event types and codes (linux/input-event-codes.h)
const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const EV_ABS: u16 = 0x03;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_Z: u16 = 0x02;
const ABS_RX: u16 = 0x03;
const ABS_RY: u16 = 0x04;
const ABS_RZ: u16 = 0x05;
const REL_X: u16 = 0x00;
const REL_Y: u16 = 0x01;
const PRESS: i32 = 1;
const RELEASE: i32 = 0;

/// How often to look for devices that appeared.
const RESCAN_EVERY: Duration = Duration::from_secs(2);

/// How often a stick or a mouse's motion may be told: each one is a script
/// run in the page.
const MOTION_EVERY: Duration = Duration::from_millis(50);

/// A stick must move this much more to be told again.
const STICK_STEP: f32 = 0.1;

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

/// What a device is watched as, from its maker and what it has: a pad, a
/// keyboard to type on, or a mouse. None for the homescreen's remote, which
/// is not for playing, and for the box's own buttons and the like.
pub fn watched_as(vendor: u16, product: u16, keys: &[u16], rel: &[u16]) -> Option<Family> {
    const BTN_SOUTH: u16 = 0x130;
    if is_homescreen_remote(vendor, product) {
        None
    } else if keys.contains(&BTN_SOUTH) {
        Some(Family::Pad)
    } else if is_keyboard(keys) {
        Some(Family::Keyboard)
    } else if is_mouse(keys, rel) {
        Some(Family::Mouse)
    } else {
        None
    }
}

/// One stick's state: where it is, where it was last told to be, and when.
#[derive(Default)]
struct Stick {
    at: (f32, f32),
    told: (f32, f32),
    told_at: Option<Instant>,
}

/// Turns one device's raw events into what the launch screen is told: its
/// buttons going down and up, its sticks and its motion, the latter two no
/// more often than `MOTION_EVERY`.
pub struct Translator {
    family: Family,
    /// Each axis the device has, with its range.
    axes: HashMap<u16, (i32, i32)>,
    /// Z and RZ are triggers when the pad has a right stick of its own;
    /// otherwise they are that stick.
    z_is_trigger: bool,
    sticks: [Stick; 2],
    triggers: [bool; 2],
    motion: (i32, i32),
    motion_told_at: Option<Instant>,
}

impl Translator {
    pub fn new(family: Family, axes: HashMap<u16, (i32, i32)>) -> Self {
        let z_is_trigger = axes.contains_key(&ABS_RX);
        Self {
            family,
            axes,
            z_is_trigger,
            sticks: Default::default(),
            triggers: [false; 2],
            motion: (0, 0),
            motion_told_at: None,
        }
    }

    pub fn event(&mut self, ev_type: u16, code: u16, value: i32, now: Instant) -> Vec<Control> {
        let button = |name: Option<&'static str>, value: i32| match (name, value) {
            (Some(name), PRESS | RELEASE) => vec![Control::Button { name, down: value == PRESS }],
            _ => vec![],
        };
        match (self.family, ev_type) {
            (Family::Pad, EV_KEY) => button(pad_button(code), value),
            (Family::Keyboard, EV_KEY) => button(key_region(code), value),
            (Family::Mouse, EV_KEY) => button(mouse_button(code), value),
            (Family::Pad, EV_ABS) => self.axis(code, value, now),
            (Family::Mouse, EV_REL) => self.moved(code, value, now),
            _ => vec![],
        }
    }

    fn axis(&mut self, code: u16, value: i32, now: Instant) -> Vec<Control> {
        if code == ABS_HAT0X || code == ABS_HAT0Y {
            return hat(code, value).iter().map(|&(name, down)| Control::Button { name, down }).collect();
        }
        let Some(&(min, max)) = self.axes.get(&code) else { return vec![] };
        let (which, x_axis) = match code {
            ABS_X => (0, true),
            ABS_Y => (0, false),
            ABS_RX => (1, true),
            ABS_RY => (1, false),
            ABS_Z | ABS_RZ if self.z_is_trigger => return self.trigger(code, value, min, max),
            ABS_Z => (1, true),
            ABS_RZ => (1, false),
            _ => return vec![],
        };
        let v = stick(value, min, max);
        let s = &mut self.sticks[which];
        if x_axis {
            s.at.0 = v;
        } else {
            s.at.1 = v;
        }
        let centred = s.at == (0.0, 0.0);
        let moved = (s.at.0 - s.told.0).abs() >= STICK_STEP || (s.at.1 - s.told.1).abs() >= STICK_STEP;
        let due = s.told_at.is_none_or(|t| now.duration_since(t) >= MOTION_EVERY);
        if (centred && s.told != (0.0, 0.0)) || (moved && due) {
            s.told = s.at;
            s.told_at = Some(now);
            let name = if which == 0 { "lstick" } else { "rstick" };
            return vec![Control::Stick { name, x: s.at.0, y: s.at.1 }];
        }
        vec![]
    }

    fn trigger(&mut self, code: u16, value: i32, min: i32, max: i32) -> Vec<Control> {
        let (i, name) = if code == ABS_Z { (0, "l2") } else { (1, "r2") };
        let down = max > min && (value - min) as f32 / (max - min) as f32 > 0.5;
        if down == self.triggers[i] {
            return vec![];
        }
        self.triggers[i] = down;
        vec![Control::Button { name, down }]
    }

    fn moved(&mut self, code: u16, value: i32, now: Instant) -> Vec<Control> {
        match code {
            REL_X => self.motion.0 += value,
            REL_Y => self.motion.1 += value,
            _ => return vec![],
        }
        let due = self.motion_told_at.is_none_or(|t| now.duration_since(t) >= MOTION_EVERY);
        if !due || self.motion == (0, 0) {
            return vec![];
        }
        let (dx, dy) = std::mem::take(&mut self.motion);
        self.motion_told_at = Some(now);
        vec![Control::Motion { dx, dy }]
    }
}

/// The nodes looked at: being read, or found not to be watched. A reader that
/// ends hands its node back, so the device is read again if it is still there
/// or comes back; a node that went away is forgotten.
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

/// Where the devices' comings, goings and controls go: the launch screen's
/// controller test. It only watches; the same presses still navigate.
pub trait PadSink: Send + Sync {
    fn emit(&self, event: &PadEvent);
}

/// The devices connected, as slots numbered within each family, and what
/// each one looks like.
#[derive(Default)]
pub struct Registry {
    slots: HashMap<Family, PadSlots>,
    kinds: HashMap<(Family, u8), DeviceType>,
}

impl Registry {
    /// `id` connected as one of `family`, looking like `kind`: its slot.
    pub fn connect(&mut self, family: Family, id: &str, kind: DeviceType) -> u8 {
        let slot = self.slots.entry(family).or_default().connect(id);
        self.kinds.insert((family, slot), kind);
        slot
    }

    pub fn disconnect(&mut self, family: Family, id: &str) {
        if let Some(slots) = self.slots.get_mut(&family) {
            slots.disconnect(id);
        }
    }

    /// The devices connected: pads first, then keyboards, then mice, each by slot.
    pub fn devices(&self) -> Vec<Device> {
        [Family::Pad, Family::Keyboard, Family::Mouse]
            .into_iter()
            .flat_map(|family| {
                let slots = self.slots.get(&family).map(PadSlots::connected).unwrap_or_default();
                slots.into_iter().map(move |slot| Device {
                    family,
                    slot,
                    kind: self.kinds.get(&(family, slot)).copied().unwrap_or(DeviceType::Generic),
                })
            })
            .collect()
    }
}

/// The launch screen is showing its controller test.
static WATCHING: AtomicBool = AtomicBool::new(false);

pub fn set_watching(on: bool) {
    WATCHING.store(on, Ordering::Relaxed);
}

pub fn watching() -> bool {
    WATCHING.load(Ordering::Relaxed)
}

static REGISTRY: Mutex<Option<Registry>> = Mutex::new(None);

fn with_registry<T>(f: impl FnOnce(&mut Registry) -> T) -> T {
    f(REGISTRY.lock().unwrap().get_or_insert_with(Registry::default))
}

/// The devices connected now, for a page that has just opened.
pub fn connected_devices() -> Vec<Device> {
    with_registry(|r| r.devices())
}

/// A name for a device that stays the same when it reconnects on a new node:
/// its Bluetooth address (uniq) if it has one, else where it is plugged in,
/// else the node itself.
pub fn pad_id(uniq: Option<&str>, phys: Option<&str>, node: &std::path::Path) -> String {
    [uniq, phys]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| node.display().to_string())
}

/// The axes a device has, with their ranges.
fn axes_of(dev: &evdev::Device) -> HashMap<u16, (i32, i32)> {
    let Ok(abs) = dev.get_abs_state() else { return HashMap::new() };
    dev.supported_absolute_axes()
        .map(|axes| {
            axes.iter()
                .filter_map(|a| abs.get(a.0 as usize).map(|s| (a.0, (s.minimum, s.maximum))))
                .collect()
        })
        .unwrap_or_default()
}

/// Read every gamepad, keyboard and mouse, now and as they connect. Pads'
/// directions go to `sink`, as they steer the homescreen; everything done on
/// any of them goes to `pads`, for the launch screen. Runs forever in
/// background threads.
pub fn spawn_gamepad_reader(sink: Arc<dyn InputSink>, pads: Arc<dyn PadSink>) {
    let layout = layout_from_env();
    eprintln!("gamepad: {layout:?} layout");
    let nodes: Arc<Mutex<Nodes>> = Arc::default();
    std::thread::spawn(move || loop {
        let fresh = nodes.lock().unwrap().fresh(&event_nodes());
        for node in fresh {
            let Ok(mut dev) = evdev::Device::open(&node.0) else { continue };
            let input = dev.input_id();
            let (vendor, product) = (input.vendor(), input.product());
            let keys: Vec<u16> = dev.supported_keys().map(|k| k.iter().map(|k| k.code()).collect()).unwrap_or_default();
            let rel: Vec<u16> = dev.supported_relative_axes().map(|r| r.iter().map(|r| r.0).collect()).unwrap_or_default();
            let Some(family) = watched_as(vendor, product, &keys, &rel) else { continue };
            let name = dev.name().unwrap_or("?").to_string();
            let kind = match family {
                Family::Pad => pad_type(vendor, product, &name),
                Family::Keyboard => DeviceType::Keyboard,
                Family::Mouse => DeviceType::Mouse,
            };
            let id = pad_id(dev.unique_name(), dev.physical_path(), &node.0);
            let slot = with_registry(|r| r.connect(family, &id, kind));
            eprintln!(
                "input: reading {} ({name}, {vendor:04x}:{product:04x}, uniq={}, phys={}) as {}:{slot}",
                node.0.display(),
                dev.unique_name().unwrap_or(""),
                dev.physical_path().unwrap_or(""),
                family.as_str(),
            );
            pads.emit(&PadEvent::Connected(connected_devices()));
            let mut translator = Translator::new(family, axes_of(&dev));
            let (sink, pads, nodes) = (sink.clone(), pads.clone(), nodes.clone());
            std::thread::spawn(move || {
                while let Ok(events) = dev.fetch_events() {
                    for ev in events {
                        let (kind, code, value) = (ev.event_type().0, ev.code(), ev.value());
                        for control in translator.event(kind, code, value, Instant::now()) {
                            pads.emit(&PadEvent::Input { family, slot, control });
                        }
                        if family != Family::Pad {
                            continue;
                        }
                        if let Some(dir) = classify_evdev(layout, kind, code, value) {
                            sink.emit(&InputEvent { dir, source: Source::Gamepad });
                        }
                    }
                }
                eprintln!("input: {} went away", node.0.display());
                with_registry(|r| r.disconnect(family, &id));
                pads.emit(&PadEvent::Connected(connected_devices()));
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

    // --- what the launch screen hears of each device ---

    use home_player_shell_core::input::pads::{Control, DeviceType, Family};
    use std::time::{Duration, Instant};

    fn xpad_axes() -> HashMap<u16, (i32, i32)> {
        HashMap::from([
            (ABS_X, (-32768, 32767)),
            (ABS_Y, (-32768, 32767)),
            (ABS_RX, (-32768, 32767)),
            (ABS_RY, (-32768, 32767)),
            (ABS_Z, (0, 255)),
            (ABS_RZ, (0, 255)),
        ])
    }

    fn button(name: &'static str, down: bool) -> Control {
        Control::Button { name, down }
    }

    #[test]
    fn a_pads_buttons_go_down_and_up_but_never_repeat() {
        let mut t = Translator::new(Family::Pad, xpad_axes());
        let now = Instant::now();
        assert_eq!(t.event(EV_KEY, 0x130, 1, now), vec![button("south", true)]);
        assert_eq!(t.event(EV_KEY, 0x130, 2, now), vec![]);
        assert_eq!(t.event(EV_KEY, 0x130, 0, now), vec![button("south", false)]);
        assert_eq!(t.event(EV_KEY, 0x2ff, 1, now), vec![], "a button with no name");
    }

    #[test]
    fn the_dpad_lights_the_way_pushed() {
        let mut t = Translator::new(Family::Pad, xpad_axes());
        let now = Instant::now();
        assert_eq!(t.event(EV_ABS, 0x10, -1, now), vec![button("left", true), button("right", false)]);
    }

    #[test]
    fn a_trigger_is_down_past_half_way_and_said_once() {
        let mut t = Translator::new(Family::Pad, xpad_axes());
        let now = Instant::now();
        assert_eq!(t.event(EV_ABS, ABS_Z, 100, now), vec![]);
        assert_eq!(t.event(EV_ABS, ABS_Z, 200, now), vec![button("l2", true)]);
        assert_eq!(t.event(EV_ABS, ABS_Z, 255, now), vec![]);
        assert_eq!(t.event(EV_ABS, ABS_Z, 10, now), vec![button("l2", false)]);
    }

    #[test]
    fn without_a_right_stick_of_its_own_z_and_rz_are_the_right_stick() {
        // A pad over Bluetooth in D-input mode reports its right stick on Z/RZ.
        let axes = HashMap::from([(ABS_X, (0, 255)), (ABS_Y, (0, 255)), (ABS_Z, (0, 255)), (ABS_RZ, (0, 255))]);
        let mut t = Translator::new(Family::Pad, axes);
        let now = Instant::now();
        assert_eq!(t.event(EV_ABS, ABS_Z, 255, now), vec![Control::Stick { name: "rstick", x: 1.0, y: 0.0 }]);
    }

    #[test]
    fn a_stick_is_sent_at_most_every_50ms() {
        let mut t = Translator::new(Family::Pad, xpad_axes());
        let t0 = Instant::now();
        assert_eq!(t.event(EV_ABS, ABS_X, 32767, t0), vec![Control::Stick { name: "lstick", x: 1.0, y: 0.0 }]);
        assert_eq!(t.event(EV_ABS, ABS_Y, 32767, t0 + Duration::from_millis(10)), vec![]);
        assert_eq!(
            t.event(EV_ABS, ABS_Y, 32767, t0 + Duration::from_millis(60)),
            vec![Control::Stick { name: "lstick", x: 1.0, y: 1.0 }]
        );
    }

    #[test]
    fn a_stick_back_at_centre_is_always_sent() {
        let mut t = Translator::new(Family::Pad, xpad_axes());
        let t0 = Instant::now();
        t.event(EV_ABS, ABS_X, 32767, t0);
        assert_eq!(
            t.event(EV_ABS, ABS_X, 0, t0 + Duration::from_millis(5)),
            vec![Control::Stick { name: "lstick", x: 0.0, y: 0.0 }]
        );
    }

    #[test]
    fn a_stick_drifting_in_its_deadzone_says_nothing() {
        let mut t = Translator::new(Family::Pad, xpad_axes());
        let t0 = Instant::now();
        assert_eq!(t.event(EV_ABS, ABS_X, 1500, t0), vec![]);
        assert_eq!(t.event(EV_ABS, ABS_X, -2000, t0 + Duration::from_millis(100)), vec![]);
    }

    #[test]
    fn a_keyboard_says_the_region_of_each_key() {
        let mut t = Translator::new(Family::Keyboard, HashMap::new());
        let now = Instant::now();
        assert_eq!(t.event(EV_KEY, 30, 1, now), vec![button("letters", true)]);
        assert_eq!(t.event(EV_KEY, 30, 2, now), vec![]);
        assert_eq!(t.event(EV_KEY, 30, 0, now), vec![button("letters", false)]);
        assert_eq!(t.event(EV_KEY, 115, 1, now), vec![], "volume is no region");
    }

    #[test]
    fn motion_is_flushed_at_most_every_50ms() {
        let mut t = Translator::new(Family::Mouse, HashMap::new());
        let t0 = Instant::now();
        assert_eq!(t.event(EV_REL, REL_X, 3, t0), vec![Control::Motion { dx: 3, dy: 0 }]);
        assert_eq!(t.event(EV_REL, REL_X, 2, t0 + Duration::from_millis(10)), vec![]);
        assert_eq!(t.event(EV_REL, REL_Y, -4, t0 + Duration::from_millis(20)), vec![]);
        assert_eq!(
            t.event(EV_REL, REL_X, 1, t0 + Duration::from_millis(55)),
            vec![Control::Motion { dx: 3, dy: -4 }]
        );
        assert_eq!(t.event(EV_KEY, 0x110, 1, t0), vec![button("left", true)]);
        assert_eq!(t.event(EV_REL, 0x08, 1, t0 + Duration::from_millis(200)), vec![], "the wheel");
    }

    #[test]
    fn devices_are_numbered_within_their_family_and_listed_pads_first() {
        let mut r = Registry::default();
        assert_eq!(r.connect(Family::Keyboard, "kbd", DeviceType::Keyboard), 1);
        assert_eq!(r.connect(Family::Pad, "aa", DeviceType::Xbox), 1);
        assert_eq!(r.connect(Family::Pad, "bb", DeviceType::Nintendo), 2);
        let ids: Vec<(Family, u8, DeviceType)> = r.devices().iter().map(|d| (d.family, d.slot, d.kind)).collect();
        assert_eq!(
            ids,
            vec![
                (Family::Pad, 1, DeviceType::Xbox),
                (Family::Pad, 2, DeviceType::Nintendo),
                (Family::Keyboard, 1, DeviceType::Keyboard)
            ]
        );
        r.disconnect(Family::Pad, "aa");
        assert_eq!(r.devices().len(), 2);
    }

    #[test]
    fn the_remote_and_odd_key_devices_are_not_watched() {
        let pad = [0x130u16, 0x131];
        let keyboard: Vec<u16> = (16..=25).chain(30..=38).chain(44..=50).chain([57]).collect();
        assert_eq!(watched_as(0x045e, 0x028e, &pad, &[]), Some(Family::Pad));
        assert_eq!(watched_as(0x046d, 0xc545, &keyboard, &[]), Some(Family::Keyboard));
        assert_eq!(watched_as(0x046d, 0x4074, &[0x110, 0x111], &[0, 1, 8]), Some(Family::Mouse));
        assert_eq!(watched_as(0x1915, 0x1001, &keyboard, &[]), None, "the air mouse's keyboard");
        assert_eq!(watched_as(0x1915, 0x1001, &[0x110], &[0, 1]), None, "the air mouse");
        assert_eq!(watched_as(0, 1, &[116], &[]), None, "a power button");
    }
}
