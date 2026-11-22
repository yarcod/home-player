//! The pads, keyboards and mice the TV sees, as the shell reports them, for
//! the launch screen's controller test: each device used since the launch
//! began, with what is pressed on it now. It only watches; the same presses
//! still steer.
//!
//! A device shows once it is used, not when it connects: a pad's receiver is
//! connected even with its pad switched off, and is no one to show.

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// A device the shell says is connected: its id (`pad:1`, `keyboard:1`,
/// `mouse:1`) and what it looks like (`xbox`, `playstation`, `nintendo`,
/// `generic`, `keyboard`, `mouse`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub kind: String,
}

/// What the shell says of the devices through `window.__HOMEPLAYER_PAD__`.
#[derive(Debug, Clone, PartialEq)]
pub enum PadEvent {
    /// The devices connected now, after one came or went.
    Connected(Vec<DeviceInfo>),
    /// A button (a pad's, a keyboard's region, a mouse's) went down or up.
    Button { id: String, control: String, down: bool },
    /// A pad's stick (`lstick`, `rstick`) is at x, y, each -1..1.
    Stick { id: String, control: String, x: f64, y: f64 },
    /// A mouse moved by this much.
    Motion { id: String, dx: i32, dy: i32 },
}

fn get(obj: &JsValue, key: &str) -> Option<JsValue> {
    js_sys::Reflect::get(obj, &JsValue::from_str(key)).ok().filter(|v| !v.is_undefined() && !v.is_null())
}

fn device_info(obj: &JsValue) -> Option<DeviceInfo> {
    Some(DeviceInfo { id: get(obj, "id")?.as_string()?, kind: get(obj, "type")?.as_string()? })
}

/// The devices in a `connected` event or a `gamepads()` answer.
pub fn parse_devices(list: &JsValue) -> Option<Vec<DeviceInfo>> {
    list.is_array().then(|| js_sys::Array::from(list).iter().filter_map(|d| device_info(&d)).collect())
}

pub fn parse_pad_event(evt: &JsValue) -> Option<PadEvent> {
    match get(evt, "kind")?.as_string()?.as_str() {
        "connected" => Some(PadEvent::Connected(parse_devices(&get(evt, "devices")?)?)),
        "input" => {
            let id = get(evt, "id")?.as_string()?;
            let control = get(evt, "control")?.as_string()?;
            let num = |key: &str| get(evt, key).and_then(|v| v.as_f64());
            if control == "motion" {
                return Some(PadEvent::Motion { id, dx: num("dx")? as i32, dy: num("dy")? as i32 });
            }
            if let Some(down) = get(evt, "down").and_then(|v| v.as_bool()) {
                return Some(PadEvent::Button { id, control, down });
            }
            Some(PadEvent::Stick { id, control, x: num("x")?, y: num("y")? })
        }
        _ => None,
    }
}

/// A device on the launch screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub id: String,
    pub kind: String,
    /// The player number, for a pad.
    pub label: Option<u8>,
    /// Still connected; one that went stays, dimmed, rather than the row
    /// shuffling under it.
    pub present: bool,
    /// The controls held down now, in the order pressed.
    pub held: Vec<String>,
    /// The left and right sticks.
    pub sticks: [(f64, f64); 2],
    /// A mouse's dot, each way -1..1.
    pub cursor: (f64, f64),
}

/// How far the dot moves per unit of mouse motion.
const CURSOR_SCALE: f64 = 0.02;

/// The devices connected, and those used during this launch.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pads {
    connected: Vec<DeviceInfo>,
    shown: Vec<Shown>,
}

/// What a device looks like before the shell has said: by its id's family.
fn kind_from_id(id: &str) -> String {
    match id.split(':').next() {
        Some("keyboard") => "keyboard",
        Some("mouse") => "mouse",
        _ => "generic",
    }
    .to_string()
}

impl Pads {
    pub fn apply(&mut self, event: PadEvent) {
        match event {
            PadEvent::Connected(devices) => {
                for s in &mut self.shown {
                    match devices.iter().find(|d| d.id == s.id) {
                        Some(d) => {
                            s.present = true;
                            s.kind = d.kind.clone();
                        }
                        None => {
                            s.present = false;
                            s.held.clear();
                            s.sticks = [(0.0, 0.0); 2];
                        }
                    }
                }
                self.connected = devices;
            }
            PadEvent::Button { id, control, down } => {
                if !down && !self.shown.iter().any(|s| s.id == id) {
                    return;
                }
                let s = self.used(&id);
                s.held.retain(|c| *c != control);
                if down {
                    s.held.push(control);
                }
            }
            PadEvent::Stick { id, control, x, y } => {
                if (x, y) == (0.0, 0.0) && !self.shown.iter().any(|s| s.id == id) {
                    return;
                }
                let which = usize::from(control == "rstick");
                self.used(&id).sticks[which] = (x, y);
            }
            PadEvent::Motion { id, dx, dy } => {
                let s = self.used(&id);
                s.cursor.0 = (s.cursor.0 + dx as f64 * CURSOR_SCALE).clamp(-1.0, 1.0);
                s.cursor.1 = (s.cursor.1 + dy as f64 * CURSOR_SCALE).clamp(-1.0, 1.0);
            }
        }
    }

    /// The device `id`, shown from now on if it wasn't.
    fn used(&mut self, id: &str) -> &mut Shown {
        if let Some(i) = self.shown.iter().position(|s| s.id == id) {
            let s = &mut self.shown[i];
            s.present = true;
            return s;
        }
        let kind = self.connected.iter().find(|d| d.id == id).map(|d| d.kind.clone()).unwrap_or_else(|| kind_from_id(id));
        let label = id.strip_prefix("pad:").and_then(|n| n.parse().ok());
        self.shown.push(Shown {
            id: id.to_string(),
            kind,
            label,
            present: true,
            held: Vec::new(),
            sticks: [(0.0, 0.0); 2],
            cursor: (0.0, 0.0),
        });
        self.shown.last_mut().expect("just pushed")
    }

    /// The devices used this launch, in the order first used.
    pub fn shown(&self) -> Vec<Shown> {
        self.shown.clone()
    }

    /// Something is connected that could be used: worth asking for a press.
    pub fn any_connected(&self) -> bool {
        !self.connected.is_empty() || !self.shown.is_empty()
    }

    /// A new launch shows no one until they press something.
    pub fn new_launch(&mut self) {
        self.shown.clear();
    }
}

/// Install window.__HOMEPLAYER_PAD__, which the shell calls, and ask it
/// which devices are already there: they connected before this page opened.
pub fn register_pads(on_event: impl Fn(PadEvent) + Clone + 'static) {
    let Some(win) = web_sys::window() else { return };
    let on = on_event.clone();
    let cb = Closure::<dyn Fn(JsValue)>::new(move |evt: JsValue| {
        if let Some(event) = parse_pad_event(&evt) {
            on(event);
        }
    });
    let _ = js_sys::Reflect::set(&win, &"__HOMEPLAYER_PAD__".into(), cb.as_ref());
    cb.forget();
    spawn_local(async move {
        if let Some(devices) = crate::bridge::gamepads().await {
            on_event(PadEvent::Connected(devices));
        }
    });
}
