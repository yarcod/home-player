use std::sync::Arc;

use home_player_shell_core::bridge::dispatch::dispatch;

use crate::bridge::{Action, Bridge, BridgeError, GpuPicker, OsLauncher, ProfileStore, CAPABILITIES};
use crate::commands::pick_and_persist;

pub struct DesktopBridge {
    pub launcher: Arc<dyn OsLauncher>,
    pub profiles: Arc<dyn ProfileStore>,
    pub picker: Arc<dyn GpuPicker>,
}

impl Bridge for DesktopBridge {
    fn capabilities(&self) -> Vec<String> {
        CAPABILITIES.iter().map(|s| s.to_string()).collect()
    }

    fn launch(&self, action: Action) -> Result<(), BridgeError> {
        dispatch(self.launcher.as_ref(), self.profiles.as_ref(), &action)
    }

    fn pick_gpu_profile(&self, game_id: &str) -> Result<Option<String>, BridgeError> {
        pick_and_persist(self.picker.as_ref(), self.profiles.as_ref(), game_id)
            .map_err(BridgeError::Failed)
    }
}

/// cfg-select the bridge for the current platform (spec R2; EXACT signature).
/// The Android arm (AndroidBridge) is supplied by Plan E.
/// DialogGpuPicker holds a deferred AppHandle (OnceLock) set in setup, so this
/// stays parameterless.
#[cfg(not(target_os = "android"))]
pub fn select_bridge() -> Box<dyn Bridge> {
    use crate::bridge::{
        gpu_picker::DialogGpuPicker, os_launcher::SystemLauncher,
        profiles::{default_profiles_path, FileProfileStore},
    };
    Box::new(DesktopBridge {
        launcher: Arc::new(SystemLauncher),
        profiles: Arc::new(FileProfileStore::new(default_profiles_path())),
        picker: Arc::new(DialogGpuPicker::new_deferred()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeLauncher(RefCell<Vec<String>>);
    impl OsLauncher for FakeLauncher {
        fn exec(&self, v: &str) -> Result<(), BridgeError> {
            self.0.borrow_mut().push(format!("exec:{v}"));
            Ok(())
        }
        fn dbus(&self, _v: &str) -> Result<(), BridgeError> {
            Ok(())
        }
        fn moonlight(&self, _h: &str, _a: &str, _g: Option<&str>) -> Result<(), BridgeError> {
            Ok(())
        }
        fn moonlight_pair(&self, _h: &str, _pin: &str) -> Result<(), BridgeError> {
            Ok(())
        }
    }
    unsafe impl Sync for FakeLauncher {}

    struct MemProfiles(Mutex<HashMap<String, String>>);
    impl ProfileStore for MemProfiles {
        fn get(&self, id: &str) -> Option<String> {
            self.0.lock().unwrap().get(id).cloned()
        }
        fn set(&self, id: &str, p: &str) -> Result<(), BridgeError> {
            if !crate::bridge::profiles::is_valid_profile(p) {
                return Err(BridgeError::Failed("invalid".into()));
            }
            self.0.lock().unwrap().insert(id.into(), p.into());
            Ok(())
        }
    }
    struct FixedPicker(Option<String>);
    impl GpuPicker for FixedPicker {
        fn pick(&self, _g: &str, _c: Option<&str>) -> Option<String> {
            self.0.clone()
        }
    }

    fn bridge(picked: Option<String>) -> DesktopBridge {
        DesktopBridge {
            launcher: Arc::new(FakeLauncher::default()),
            profiles: Arc::new(MemProfiles(Mutex::new(HashMap::new()))),
            picker: Arc::new(FixedPicker(picked)),
        }
    }

    #[test]
    fn capabilities_are_the_full_tv_set_incl_details() {
        assert_eq!(
            bridge(None).capabilities(),
            vec!["play_video", "exec", "dbus", "moonlight", "details"]
        );
    }

    #[test]
    fn launch_routes_through_dispatch() {
        let b = bridge(None);
        b.launch(Action { r#type: "exec".into(), value: "steam".into() }).unwrap();
    }

    #[test]
    fn launch_details_is_unsupported_via_bridge() {
        let b = bridge(None);
        let err = b
            .launch(Action { r#type: "details".into(), value: "x".into() })
            .unwrap_err();
        assert!(matches!(err, BridgeError::Unsupported(_)));
    }

    #[test]
    fn pick_gpu_profile_persists() {
        let b = bridge(Some("Q-24C".into()));
        assert_eq!(b.pick_gpu_profile("g1").unwrap(), Some("Q-24C".to_string()));
    }
}
