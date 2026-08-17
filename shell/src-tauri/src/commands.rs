use std::sync::Arc;

use crate::bridge::{Action, Bridge};

pub struct AppState {
    pub bridge: Arc<dyn Bridge>,
}

#[tauri::command]
pub fn bridge_capabilities(state: tauri::State<'_, AppState>) -> Vec<String> {
    state.bridge.capabilities()
}

#[tauri::command]
pub fn bridge_launch(
    state: tauri::State<'_, AppState>,
    action: Action,
) -> Result<(), String> {
    state.bridge.launch(action).map_err(|e| e.to_string())
}
