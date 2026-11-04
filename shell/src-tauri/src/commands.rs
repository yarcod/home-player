use std::sync::Arc;

use crate::bridge::{Action, Bridge};

pub struct AppState {
    pub bridge: Arc<dyn Bridge>,
}

#[tauri::command]
pub fn bridge_capabilities(state: tauri::State<'_, AppState>) -> Vec<String> {
    state.bridge.capabilities()
}

/// Get out of the way of whatever desktop is underneath. Its window list is the way
/// back, so this does nothing useful under a compositor that has neither.
#[tauri::command]
pub fn bridge_show_desktop(window: tauri::WebviewWindow) -> Result<(), String> {
    window.minimize().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bridge_launch(
    state: tauri::State<'_, AppState>,
    action: Action,
) -> Result<(), String> {
    state.bridge.launch(action).map_err(|e| e.to_string())
}
