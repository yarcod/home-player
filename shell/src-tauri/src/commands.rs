use std::sync::Arc;

use crate::bridge::{Action, Bridge};

pub struct AppState {
    pub bridge: Arc<dyn Bridge>,
}

#[tauri::command]
pub fn bridge_capabilities(state: tauri::State<'_, AppState>) -> Vec<String> {
    state.bridge.capabilities()
}

/// Get out of the way of whatever desktop is underneath. The remote's Home is the
/// way back, so this does nothing useful under a compositor that has no desktop.
#[tauri::command]
pub fn bridge_show_desktop(window: tauri::WebviewWindow) -> Result<(), String> {
    // Hidden rather than minimized, as a Wayland client has no way to bring
    // itself back from minimized when the remote's Home asks for it.
    window.hide().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bridge_launch(
    state: tauri::State<'_, AppState>,
    action: Action,
) -> Result<(), String> {
    state.bridge.launch(action).map_err(|e| e.to_string())
}

/// Keep the homescreen in front while an app or stream opens behind it
/// (`hold`), or stop holding without showing it, as on the way back.
#[tauri::command(async)]
pub fn bridge_hold_front(hold: bool) -> Result<(), String> {
    crate::hold::invoke_logged(if hold { crate::hold::HOLD } else { crate::hold::RELEASE })
}

/// Bring what opened behind the homescreen to the front, focused. The
/// homescreen stays where it is, underneath.
#[tauri::command(async)]
pub fn bridge_reveal() -> Result<(), String> {
    crate::hold::invoke_logged(crate::hold::REVEAL)
}

/// Match the TV's refresh rate to a film (`fps`), or back to 60 Hz (`None`).
/// Never fails: a film plays at 60 Hz at worst.
#[tauri::command(async)]
pub fn bridge_set_refresh(fps: Option<f64>) -> Result<(), String> {
    crate::refresh::set(fps, true);
    Ok(())
}

/// Kill the game stream that is starting, as when its launch is backed out of.
/// Nothing happens when there is none.
#[tauri::command]
pub fn bridge_stop_stream() {
    crate::stream::stop();
}

/// End the stream on screen, as the in-game menu's "Home Player" does. Unlike
/// `bridge_stop_stream` it ends as any stream does, so the homescreen hears.
#[tauri::command]
pub fn bridge_end_stream() {
    crate::stream::end();
}

/// Close the overlay, back to whatever was in front of it.
#[tauri::command]
pub fn bridge_hide_overlay(app: tauri::AppHandle) {
    crate::windows::hide_overlay(&app);
}

/// The receiver reached its safe limit: ask, in the overlay and with focus,
/// whether to go louder. Not over a menu already open there.
#[tauri::command]
pub fn bridge_ask_volume_limit(app: tauri::AppHandle) {
    if !crate::windows::overlay_open(&app) {
        crate::windows::show_overlay(&app, crate::windows::OverlayMode::Limit);
    }
}

/// Bring the homescreen forward and send it home.
#[tauri::command]
pub fn bridge_go_home(app: tauri::AppHandle) {
    crate::windows::go_home(&app);
}

/// Bring the homescreen forward as it is, over a stream still winding down
/// after its game quit. Unlike `bridge_go_home` it is not sent home.
#[tauri::command]
pub fn bridge_bring_front(app: tauri::AppHandle) {
    crate::windows::bring_front(&app);
}

/// Quit to a store's library from the in-game menu: the game's stream ends,
/// then the homescreen comes forward and opens the library (`source`, as
/// `/stores` names it), as its own open-store does.
#[tauri::command]
pub fn bridge_open_store(app: tauri::AppHandle, source: String) {
    crate::windows::open_store(&app, source);
}

/// The devices connected now (`{id, type}` each, as `__HOMEPLAYER_PAD__`'s
/// `connected` lists them), for a page that opens after they did. Changes
/// after that come as `__HOMEPLAYER_PAD__` events.
#[tauri::command]
pub fn bridge_gamepads() -> Vec<serde_json::Value> {
    #[cfg(target_os = "linux")]
    return crate::input::gamepad::connected_devices()
        .iter()
        .map(|d| serde_json::json!({ "id": format!("{}:{}", d.family.as_str(), d.slot), "type": d.kind.as_str() }))
        .collect();
    #[cfg(not(target_os = "linux"))]
    Vec::new()
}

/// The launch screen shows its controller test (`on`), or no longer does:
/// only meanwhile is what's done on the devices told to the page.
#[tauri::command]
pub fn bridge_watch_pads(on: bool) {
    #[cfg(target_os = "linux")]
    crate::input::gamepad::set_watching(on);
    #[cfg(not(target_os = "linux"))]
    let _ = on;
}

/// Leave an Android app opened from the homescreen: stop holding what opens,
/// and send the app to Android's home, which closes its window. Unlike
/// `bridge_go_home`, the homescreen is not sent to its own home, so the
/// remote's focus stays where the app was opened from.
#[tauri::command]
pub fn bridge_leave_app() {
    // Off this thread, which may be the UI's: KWin must not be able to stall it.
    std::thread::spawn(|| crate::hold::invoke_logged(crate::hold::RELEASE));
    crate::android::leave();
}

/// Sleep, restart or shut down. The menu closes first, so the box does not
/// wake to it.
#[tauri::command]
pub fn bridge_power(app: tauri::AppHandle, action: String) -> Result<(), String> {
    let action = crate::power::PowerAction::parse(&action)
        .ok_or_else(|| format!("unknown power action: {action}"))?;
    crate::windows::hide_overlay(&app);
    crate::power::run(action)
}
