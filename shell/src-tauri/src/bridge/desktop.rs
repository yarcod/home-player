use std::sync::Arc;

use home_player_shell_core::bridge::dispatch::dispatch;

use crate::bridge::{Action, Bridge, BridgeError, OsLauncher, CAPABILITIES};

pub struct DesktopBridge {
    pub launcher: Arc<dyn OsLauncher>,
}

impl Bridge for DesktopBridge {
    fn capabilities(&self) -> Vec<String> {
        CAPABILITIES.iter().map(|s| s.to_string()).collect()
    }

    fn launch(&self, action: Action) -> Result<(), BridgeError> {
        dispatch(self.launcher.as_ref(), &action)
    }
}

/// cfg-select the bridge for the current platform (spec R2; EXACT signature).
/// The Android arm (AndroidBridge) is supplied by Plan E.
#[cfg(not(target_os = "android"))]
pub fn select_bridge() -> Box<dyn Bridge> {
    use crate::bridge::os_launcher::SystemLauncher;
    Box::new(DesktopBridge { launcher: Arc::new(SystemLauncher) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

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
        fn moonlight(&self, _h: &str, _a: &str) -> Result<(), BridgeError> {
            Ok(())
        }
        fn moonlight_pair(&self, _h: &str, _pin: &str) -> Result<(), BridgeError> {
            Ok(())
        }
    }
    unsafe impl Sync for FakeLauncher {}

    fn bridge() -> DesktopBridge {
        DesktopBridge { launcher: Arc::new(FakeLauncher::default()) }
    }

    #[test]
    fn capabilities_are_the_full_tv_set_incl_details() {
        assert_eq!(
            bridge().capabilities(),
            vec!["play_video", "exec", "dbus", "moonlight", "details"]
        );
    }

    #[test]
    fn launch_routes_through_dispatch() {
        let b = bridge();
        b.launch(Action { r#type: "exec".into(), value: "steam".into() }).unwrap();
    }

    #[test]
    fn launch_details_is_unsupported_via_bridge() {
        let b = bridge();
        let err = b
            .launch(Action { r#type: "details".into(), value: "x".into() })
            .unwrap_err();
        assert!(matches!(err, BridgeError::Unsupported(_)));
    }
}
