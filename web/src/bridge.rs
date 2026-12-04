use crate::config::Capability;
use crate::model::Action;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

fn bridge_obj() -> Option<js_sys::Object> {
    let win = web_sys::window()?;
    let v = js_sys::Reflect::get(&win, &JsValue::from_str("__HOMEPLAYER_BRIDGE__")).ok()?;
    if v.is_undefined() || v.is_null() {
        None
    } else {
        v.dyn_into::<js_sys::Object>().ok()
    }
}

fn call_fn(obj: &js_sys::Object, name: &str, args: &js_sys::Array) -> Result<JsValue, JsValue> {
    let f = js_sys::Reflect::get(obj, &JsValue::from_str(name))?;
    let func: js_sys::Function = f.dyn_into()?;
    func.apply(obj, args)
}

/// Capabilities the current host advertises, mapped to the fixed vocabulary.
/// `Details` is ALWAYS included (universally supported per spec R5; no bridge advertises it).
pub fn host_capabilities() -> Vec<Capability> {
    let mut caps = Vec::new();
    let push = |caps: &mut Vec<Capability>, c: Capability| {
        if !caps.contains(&c) {
            caps.push(c);
        }
    };
    if let Some(obj) = bridge_obj() {
        if let Ok(v) = call_fn(&obj, "capabilities", &js_sys::Array::new()) {
            for item in js_sys::Array::from(&v).iter() {
                if let Some(s) = item.as_string() {
                    if let Some(cap) = Capability::from_str(&s) {
                        push(&mut caps, cap);
                    }
                }
            }
        }
    }
    // Every client can always play_video and open details, even with no bridge.
    push(&mut caps, Capability::PlayVideo);
    push(&mut caps, Capability::Details);
    caps
}

fn action_to_js(action: &Action) -> JsValue {
    let obj = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&obj, &"type".into(), &action.action_type.as_value().into());
    let _ = js_sys::Reflect::set(&obj, &"value".into(), &action.value.as_str().into());
    obj.into()
}

/// Dispatch a NON-video action to the native shell.
pub async fn launch(action: &Action) -> Result<(), String> {
    let obj = bridge_obj().ok_or_else(|| "no bridge".to_string())?;
    let args = js_sys::Array::of1(&action_to_js(action));
    let res = call_fn(&obj, "launch", &args).map_err(|e| format!("{:?}", e))?;
    let promise: js_sys::Promise = res.dyn_into().map_err(|_| "launch did not return a Promise".to_string())?;
    JsFuture::from(promise).await.map(|_| ()).map_err(|e| format!("{:?}", e))
}

/// Dispatch a native action nothing holds a window for. Backing out of a held
/// launch leaves the window hold dismissing what opens for a while; this one
/// must not open into that, unseen, so the hold is cleared first.
pub async fn launch_unheld(action: &Action) -> Result<(), String> {
    reveal().await;
    launch(action).await
}

/// Whether this host can step aside for the desktop. A browser tab can't.
pub fn can_show_desktop() -> bool {
    has_fn("showDesktop")
}

/// Whether this host can change the TV's refresh rate for a film.
pub fn can_set_refresh() -> bool {
    has_fn("setRefresh")
}

/// Whether this page runs on the living-room TV. Only the HTPC shell drives a
/// display (it is the one host that can set the refresh rate), so that is the
/// test; a browser tab elsewhere in the house is never the TV.
pub fn is_tv() -> bool {
    can_set_refresh()
}

/// Ask for the refresh rate that suits a film of `fps`, or back to 60 Hz with
/// `None`, and wait until the TV has settled. Never fails, as a film plays on
/// whatever the TV ends up at; nothing happens on a host without the method.
pub async fn set_refresh(fps: Option<f64>) {
    if !can_set_refresh() {
        return;
    }
    let arg = fps.map_or(JsValue::NULL, JsValue::from_f64);
    if let Err(e) = call_async("setRefresh", &js_sys::Array::of1(&arg)).await {
        web_sys::console::warn_1(&format!("home-player: setRefresh failed: {e}").into());
    }
}

/// Step aside for the desktop.
pub async fn show_desktop() -> Result<(), String> {
    let obj = bridge_obj().ok_or_else(|| "no bridge".to_string())?;
    let res = call_fn(&obj, "showDesktop", &js_sys::Array::new()).map_err(|e| format!("{:?}", e))?;
    let promise: js_sys::Promise = res.dyn_into().map_err(|_| "showDesktop did not return a Promise".to_string())?;
    JsFuture::from(promise).await.map(|_| ()).map_err(|e| format!("{:?}", e))
}

async fn call_async(name: &str, args: &js_sys::Array) -> Result<(), String> {
    let obj = bridge_obj().ok_or_else(|| "no bridge".to_string())?;
    let res = call_fn(&obj, name, args).map_err(|e| format!("{:?}", e))?;
    let promise: js_sys::Promise = res.dyn_into().map_err(|_| format!("{name} did not return a Promise"))?;
    JsFuture::from(promise).await.map(|_| ()).map_err(|e| format!("{:?}", e))
}

/// Close the overlay window, back to whatever was in front of it.
pub async fn hide_overlay() -> Result<(), String> {
    call_async("hideOverlay", &js_sys::Array::new()).await
}

/// Ask, in the overlay with focus, whether to go past the safe volume.
pub async fn ask_volume_limit() -> Result<(), String> {
    call_async("askVolumeLimit", &js_sys::Array::new()).await
}

/// Bring the homescreen forward from wherever, and send it home.
pub async fn go_home() -> Result<(), String> {
    call_async("goHome", &js_sys::Array::new()).await
}

/// Bring the homescreen forward as it is, over a stream still winding down
/// after its game quit. Nothing happens on a host without a shell.
pub async fn bring_front() {
    if !has_fn("bringFront") {
        return;
    }
    if let Err(e) = call_async("bringFront", &js_sys::Array::new()).await {
        web_sys::console::warn_1(&format!("home-player: bringFront failed: {e}").into());
    }
}

/// Keep the homescreen in front while an app or stream opens behind it, so the
/// transition plays out over it (`true`), or stop holding without showing what
/// opened (`false`, the way back). Nothing happens on a host without a shell.
pub async fn hold_front(hold: bool) {
    if !has_fn("holdFront") {
        return;
    }
    if let Err(e) = call_async("holdFront", &js_sys::Array::of1(&JsValue::from_bool(hold))).await {
        web_sys::console::warn_1(&format!("home-player: holdFront failed: {e}").into());
    }
}

/// Bring what opened behind the homescreen to the front.
pub async fn reveal() {
    if !has_fn("reveal") {
        return;
    }
    if let Err(e) = call_async("reveal", &js_sys::Array::new()).await {
        web_sys::console::warn_1(&format!("home-player: reveal failed: {e}").into());
    }
}

/// Kill the game stream that is starting, as when its launch is backed out of.
/// Nothing happens on a host without a shell, or with no stream.
pub async fn stop_stream() {
    if !has_fn("stopStream") {
        return;
    }
    if let Err(e) = call_async("stopStream", &js_sys::Array::new()).await {
        web_sys::console::warn_1(&format!("home-player: stopStream failed: {e}").into());
    }
}

/// End the game stream on screen the way any stream ends, so the homescreen
/// hears it ended and does what it always does then. Unlike `stop_stream`,
/// which is for a launch backed out of before it showed. Nothing happens on a
/// host without a shell, or with no stream.
pub async fn end_stream() {
    if !has_fn("endStream") {
        return;
    }
    if let Err(e) = call_async("endStream", &js_sys::Array::new()).await {
        web_sys::console::warn_1(&format!("home-player: endStream failed: {e}").into());
    }
}

/// From the in-game menu, once the game is quit: the shell ends its stream,
/// then brings the homescreen forward to open `source`'s library. Without a
/// shell there is nothing to stream it to, so it only goes home.
pub async fn open_store(source: &str) {
    if !has_fn("openStore") {
        let _ = go_home().await;
        return;
    }
    if let Err(e) = call_async("openStore", &js_sys::Array::of1(&source.into())).await {
        web_sys::console::warn_1(&format!("home-player: openStore failed: {e}").into());
    }
}

/// The pads, keyboards and mice the shell sees now. None on a host without a
/// shell, or one too old to say.
pub async fn gamepads() -> Option<Vec<crate::pads::DeviceInfo>> {
    if !has_fn("gamepads") {
        return None;
    }
    let obj = bridge_obj()?;
    let promise: js_sys::Promise = call_fn(&obj, "gamepads", &js_sys::Array::new()).ok()?.dyn_into().ok()?;
    let devices = JsFuture::from(promise).await.ok()?;
    crate::pads::parse_devices(&devices)
}

/// Tell the shell the launch screen's controller test is showing (`true`) or
/// gone (`false`): only meanwhile does it send what's done on the devices.
/// Nothing happens on a host without a shell.
pub async fn watch_pads(on: bool) {
    if !has_fn("watchPads") {
        return;
    }
    if let Err(e) = call_async("watchPads", &js_sys::Array::of1(&JsValue::from_bool(on))).await {
        web_sys::console::warn_1(&format!("home-player: watchPads failed: {e}").into());
    }
}

/// Send an Android app opened from here back to Android's home, and stop
/// holding what opens. Unlike `go_home`, the homescreen keeps its place.
/// Nothing happens on a host without a shell.
pub async fn leave_app() {
    if !has_fn("leaveApp") {
        return;
    }
    if let Err(e) = call_async("leaveApp", &js_sys::Array::new()).await {
        web_sys::console::warn_1(&format!("home-player: leaveApp failed: {e}").into());
    }
}

fn has_fn(name: &str) -> bool {
    bridge_obj()
        .and_then(|obj| js_sys::Reflect::get(&obj, &name.into()).ok())
        .is_some_and(|f| f.is_function())
}

/// "suspend", "reboot" or "poweroff" the box.
pub async fn power(action: &str) -> Result<(), String> {
    call_async("power", &js_sys::Array::of1(&JsValue::from_str(action))).await
}

/// If no host installed a bridge, install a browser-only stub advertising only play_video.
pub fn install_browser_stub_if_absent() {
    if bridge_obj().is_some() {
        return;
    }
    let win = match web_sys::window() {
        Some(w) => w,
        None => return,
    };
    let stub = js_sys::Object::new();

    let caps_fn = Closure::<dyn Fn() -> js_sys::Array>::new(|| {
        js_sys::Array::of1(&JsValue::from_str("play_video"))
    });
    let _ = js_sys::Reflect::set(&stub, &"capabilities".into(), caps_fn.as_ref());
    caps_fn.forget();

    let launch_fn = Closure::<dyn Fn(JsValue) -> js_sys::Promise>::new(|_action: JsValue| {
        js_sys::Promise::reject(&JsValue::from_str("unsupported in browser"))
    });
    let _ = js_sys::Reflect::set(&stub, &"launch".into(), launch_fn.as_ref());
    launch_fn.forget();

    let _ = js_sys::Reflect::set(&win, &"__HOMEPLAYER_BRIDGE__".into(), &stub);
}
