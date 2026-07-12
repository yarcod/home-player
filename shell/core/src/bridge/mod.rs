pub mod action;
pub mod dispatch;
pub mod profiles;

pub use action::{Action, CAPABILITIES};

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("capability not supported: {0}")]
    Unsupported(String),
    #[error("launch failed: {0}")]
    Failed(String),
}

/// The single cross-plan bridge contract (spec R2). Plan E's AndroidBridge and
/// Plan D's DesktopBridge both implement this trait. The Tauri command layer and
/// the injected window.__HOMEPLAYER_BRIDGE__ call through `dyn Bridge`.
pub trait Bridge: Send + Sync {
    fn capabilities(&self) -> Vec<String>;
    fn launch(&self, action: Action) -> Result<(), BridgeError>;
    fn pick_gpu_profile(&self, game_id: &str) -> Result<Option<String>, BridgeError>;
}

/// Per-game GPU profile persistence, behind a trait so dispatch is testable.
pub trait ProfileStore: Send + Sync {
    fn get(&self, game_id: &str) -> Option<String>;
    fn set(&self, game_id: &str, profile: &str) -> Result<(), BridgeError>;
}

/// All OS-touching launch operations, behind a trait so dispatch is testable.
/// D-internal seam (NOT the cross-plan contract); DesktopBridge wraps it.
pub trait OsLauncher: Send + Sync {
    fn exec(&self, value: &str) -> Result<(), BridgeError>;
    fn dbus(&self, value: &str) -> Result<(), BridgeError>;
    fn moonlight(
        &self,
        vm_host: &str,
        sunshine_app: &str,
        gpu_profile: Option<&str>,
    ) -> Result<(), BridgeError>;
    /// Open a pair request against `vm_host` using a backend-issued PIN. The
    /// backend feeds the same PIN to Sunshine, so the user never sees one.
    fn moonlight_pair(&self, vm_host: &str, pin: &str) -> Result<(), BridgeError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A mock OsLauncher that records calls for assertion.
    struct MockOs {
        calls: Mutex<Vec<String>>,
        fail_exec: bool,
    }

    impl MockOs {
        fn new() -> Self {
            Self { calls: Mutex::new(vec![]), fail_exec: false }
        }

        fn new_failing_exec() -> Self {
            Self { calls: Mutex::new(vec![]), fail_exec: true }
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl OsLauncher for MockOs {
        fn exec(&self, value: &str) -> Result<(), BridgeError> {
            if self.fail_exec {
                return Err(BridgeError::Failed(format!("exec failed: {value}")));
            }
            self.calls.lock().unwrap().push(format!("exec:{value}"));
            Ok(())
        }

        fn dbus(&self, value: &str) -> Result<(), BridgeError> {
            self.calls.lock().unwrap().push(format!("dbus:{value}"));
            Ok(())
        }

        fn moonlight(
            &self,
            vm_host: &str,
            sunshine_app: &str,
            gpu_profile: Option<&str>,
        ) -> Result<(), BridgeError> {
            let profile = gpu_profile.unwrap_or("none");
            self.calls.lock().unwrap().push(format!("moonlight:{vm_host}|{sunshine_app}|{profile}"));
            Ok(())
        }

        fn moonlight_pair(&self, vm_host: &str, pin: &str) -> Result<(), BridgeError> {
            self.calls.lock().unwrap().push(format!("moonlight_pair:{vm_host}|{pin}"));
            Ok(())
        }
    }

    /// A minimal Bridge impl backed by a MockOs, to verify the contract is implementable.
    struct MockBridge {
        os: MockOs,
    }

    impl MockBridge {
        fn new() -> Self {
            Self { os: MockOs::new() }
        }

        fn new_failing_exec() -> Self {
            Self { os: MockOs::new_failing_exec() }
        }
    }

    impl Bridge for MockBridge {
        fn capabilities(&self) -> Vec<String> {
            CAPABILITIES.iter().map(|s| s.to_string()).collect()
        }

        fn launch(&self, action: Action) -> Result<(), BridgeError> {
            match action.r#type.as_str() {
                "exec" => self.os.exec(&action.value),
                "dbus" => self.os.dbus(&action.value),
                "moonlight" => {
                    // value format: "vm_host|app_name"
                    let parts: Vec<&str> = action.value.splitn(2, '|').collect();
                    if parts.len() != 2 {
                        return Err(BridgeError::Failed(format!(
                            "moonlight value must be 'vm_host|app_name', got: {}",
                            action.value
                        )));
                    }
                    self.os.moonlight(parts[0], parts[1], None)
                }
                "play_video" => Err(BridgeError::Unsupported(
                    "play_video is handled by the web layer, not the OS launcher".to_string(),
                )),
                other => Err(BridgeError::Unsupported(format!("unknown action type: {other}"))),
            }
        }

        fn pick_gpu_profile(&self, _game_id: &str) -> Result<Option<String>, BridgeError> {
            Ok(None)
        }
    }

    #[test]
    fn bridge_capabilities_match_constant() {
        let b = MockBridge::new();
        let caps = b.capabilities();
        assert_eq!(caps, CAPABILITIES.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    }

    #[test]
    fn bridge_launch_exec_records_call() {
        let b = MockBridge::new();
        let action = Action { r#type: "exec".to_string(), value: "steam".to_string() };
        b.launch(action).unwrap();
        assert_eq!(b.os.calls(), vec!["exec:steam"]);
    }

    #[test]
    fn bridge_launch_dbus_records_call() {
        let b = MockBridge::new();
        let action = Action { r#type: "dbus".to_string(), value: "org.kde.plasmashell".to_string() };
        b.launch(action).unwrap();
        assert_eq!(b.os.calls(), vec!["dbus:org.kde.plasmashell"]);
    }

    #[test]
    fn bridge_launch_moonlight_records_call() {
        let b = MockBridge::new();
        let action = Action {
            r#type: "moonlight".to_string(),
            value: "192.168.1.100|Cyberpunk 2077".to_string(),
        };
        b.launch(action).unwrap();
        assert_eq!(b.os.calls(), vec!["moonlight:192.168.1.100|Cyberpunk 2077|none"]);
    }

    #[test]
    fn bridge_launch_play_video_returns_unsupported() {
        let b = MockBridge::new();
        let action = Action {
            r#type: "play_video".to_string(),
            value: "http://jellyfin/stream/abc".to_string(),
        };
        let err = b.launch(action).unwrap_err();
        assert!(matches!(err, BridgeError::Unsupported(_)));
    }

    #[test]
    fn bridge_launch_unknown_type_returns_unsupported() {
        let b = MockBridge::new();
        let action = Action { r#type: "unknown_action".to_string(), value: "foo".to_string() };
        let err = b.launch(action).unwrap_err();
        assert!(matches!(err, BridgeError::Unsupported(_)));
    }

    #[test]
    fn bridge_launch_exec_failure_propagates() {
        let b = MockBridge::new_failing_exec();
        let action = Action { r#type: "exec".to_string(), value: "steam".to_string() };
        let err = b.launch(action).unwrap_err();
        assert!(matches!(err, BridgeError::Failed(_)));
    }

    #[test]
    fn bridge_launch_moonlight_bad_value_returns_failed() {
        let b = MockBridge::new();
        let action = Action {
            r#type: "moonlight".to_string(),
            value: "no-pipe-separator".to_string(),
        };
        let err = b.launch(action).unwrap_err();
        assert!(matches!(err, BridgeError::Failed(_)));
    }

    #[test]
    fn pick_gpu_profile_returns_none_by_default() {
        let b = MockBridge::new();
        let result = b.pick_gpu_profile("game-123").unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn bridge_is_object_safe_as_dyn() {
        // Verify `dyn Bridge` works (object safety check at compile time)
        let b: Box<dyn Bridge> = Box::new(MockBridge::new());
        assert_eq!(b.capabilities().len(), 5);
    }

    #[test]
    fn os_launcher_is_object_safe_as_dyn() {
        // Verify `dyn OsLauncher` works (object safety check at compile time)
        let os: Box<dyn OsLauncher> = Box::new(MockOs::new());
        os.exec("steam").unwrap();
    }

    #[test]
    fn bridge_error_display_unsupported() {
        let e = BridgeError::Unsupported("play_video".to_string());
        assert_eq!(e.to_string(), "capability not supported: play_video");
    }

    #[test]
    fn bridge_error_display_failed() {
        let e = BridgeError::Failed("process exited with code 1".to_string());
        assert_eq!(e.to_string(), "launch failed: process exited with code 1");
    }
}
