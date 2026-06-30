use std::sync::Arc;

use crate::bridge::{Action, Bridge, GpuPicker, ProfileStore};

pub struct AppState {
    pub bridge: Arc<dyn Bridge>,
}

/// Core of pick_gpu_profile, free of Tauri so it is unit-testable.
/// Reused by DesktopBridge::pick_gpu_profile (Task 8a).
pub fn pick_and_persist(
    picker: &dyn GpuPicker,
    profiles: &dyn ProfileStore,
    game_id: &str,
) -> Result<Option<String>, String> {
    let current = profiles.get(game_id);
    match picker.pick(game_id, current.as_deref()) {
        Some(chosen) => {
            profiles
                .set(game_id, &chosen)
                .map_err(|e| e.to_string())?;
            Ok(Some(chosen))
        }
        None => Ok(None),
    }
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

#[tauri::command]
pub fn bridge_pick_gpu_profile(
    state: tauri::State<'_, AppState>,
    game_id: String,
) -> Result<Option<String>, String> {
    state.bridge.pick_gpu_profile(&game_id).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::BridgeError;
    use std::sync::Mutex;

    struct FixedPicker(Option<String>);
    impl GpuPicker for FixedPicker {
        fn pick(&self, _game_id: &str, _current: Option<&str>) -> Option<String> {
            self.0.clone()
        }
    }

    struct MemProfiles(Mutex<std::collections::HashMap<String, String>>);
    impl ProfileStore for MemProfiles {
        fn get(&self, game_id: &str) -> Option<String> {
            self.0.lock().unwrap().get(game_id).cloned()
        }
        fn set(&self, game_id: &str, profile: &str) -> Result<(), BridgeError> {
            if !crate::bridge::profiles::is_valid_profile(profile) {
                return Err(BridgeError::Failed("invalid".into()));
            }
            self.0.lock().unwrap().insert(game_id.into(), profile.into());
            Ok(())
        }
    }
    fn mem() -> MemProfiles {
        MemProfiles(Mutex::new(std::collections::HashMap::new()))
    }

    // (capabilities() is exercised in Task 8a via DesktopBridge::capabilities,
    // which returns the full TV set incl. "details".)

    #[test]
    fn pick_persists_chosen_profile() {
        let picker = FixedPicker(Some("Q-24C".into()));
        let profiles = mem();
        let out = pick_and_persist(&picker, &profiles, "g1").unwrap();
        assert_eq!(out, Some("Q-24C".to_string()));
        assert_eq!(profiles.get("g1"), Some("Q-24C".to_string()));
    }

    #[test]
    fn cancelled_pick_returns_none_and_persists_nothing() {
        let picker = FixedPicker(None);
        let profiles = mem();
        let out = pick_and_persist(&picker, &profiles, "g1").unwrap();
        assert_eq!(out, None);
        assert_eq!(profiles.get("g1"), None);
    }

    #[test]
    fn invalid_chosen_profile_errors() {
        let picker = FixedPicker(Some("garbage".into()));
        let profiles = mem();
        assert!(pick_and_persist(&picker, &profiles, "g1").is_err());
    }
}
