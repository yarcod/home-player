use crate::bridge::{Action, BridgeError, OsLauncher, ProfileStore};

/// Route a non-video action to the right OS launcher call.
pub fn dispatch(
    launcher: &dyn OsLauncher,
    profiles: &dyn ProfileStore,
    action: &Action,
) -> Result<(), BridgeError> {
    match action.r#type.as_str() {
        // play_video and details are handled in the web UI, never via the bridge.
        "play_video" | "details" => Err(BridgeError::Unsupported(format!(
            "{} is handled in-app, not via the bridge",
            action.r#type
        ))),
        "exec" => launcher.exec(&action.value),
        "dbus" => launcher.dbus(&action.value),
        "moonlight" => {
            let (vm_host, sunshine_app) = action
                .value
                .split_once('\t')
                .ok_or_else(|| {
                    BridgeError::Failed(
                        "moonlight value must be '<vm_host>\\t<sunshine_app>'".into(),
                    )
                })?;
            let profile = game_id_for_moonlight(vm_host, sunshine_app);
            let chosen = profiles.get(&profile);
            launcher.moonlight(vm_host, sunshine_app, chosen.as_deref())
        }
        "moonlight_pair" => {
            let (vm_host, pin) = action.value.split_once('\t').ok_or_else(|| {
                BridgeError::Failed("moonlight_pair value must be '<vm_host>\\t<pin>'".into())
            })?;
            launcher.moonlight_pair(vm_host, pin)
        }
        other => Err(BridgeError::Failed(format!("unknown action type: {other}"))),
    }
}

/// The stable per-game key used for GPU-profile persistence.
/// Mirrors v1 gamesync item id semantics: keyed by host+app.
pub fn game_id_for_moonlight(vm_host: &str, sunshine_app: &str) -> String {
    format!("moonlight:{vm_host}/{sunshine_app}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct FakeLauncher {
        calls: RefCell<Vec<String>>,
    }
    impl OsLauncher for FakeLauncher {
        fn exec(&self, value: &str) -> Result<(), BridgeError> {
            self.calls.borrow_mut().push(format!("exec:{value}"));
            Ok(())
        }
        fn dbus(&self, value: &str) -> Result<(), BridgeError> {
            self.calls.borrow_mut().push(format!("dbus:{value}"));
            Ok(())
        }
        fn moonlight(
            &self,
            vm_host: &str,
            sunshine_app: &str,
            gpu_profile: Option<&str>,
        ) -> Result<(), BridgeError> {
            self.calls.borrow_mut().push(format!(
                "moonlight:{vm_host}/{sunshine_app}/{}",
                gpu_profile.unwrap_or("none")
            ));
            Ok(())
        }
        fn moonlight_pair(&self, vm_host: &str, pin: &str) -> Result<(), BridgeError> {
            self.calls
                .borrow_mut()
                .push(format!("moonlight_pair:{vm_host}/{pin}"));
            Ok(())
        }
    }
    // FakeLauncher uses RefCell (not Sync); only used single-threaded in tests.
    unsafe impl Sync for FakeLauncher {}

    struct FakeProfiles {
        profile: Option<String>,
    }
    impl ProfileStore for FakeProfiles {
        fn get(&self, _game_id: &str) -> Option<String> {
            self.profile.clone()
        }
        fn set(&self, _game_id: &str, _profile: &str) -> Result<(), BridgeError> {
            Ok(())
        }
    }

    fn act(t: &str, v: &str) -> Action {
        Action { r#type: t.into(), value: v.into() }
    }

    #[test]
    fn exec_routes_to_launcher_exec() {
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: None };
        dispatch(&l, &p, &act("exec", "steam")).unwrap();
        assert_eq!(l.calls.borrow().as_slice(), ["exec:steam"]);
    }

    #[test]
    fn dbus_routes_to_launcher_dbus() {
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: None };
        dispatch(&l, &p, &act("dbus", "org.foo /Bar baz")).unwrap();
        assert_eq!(l.calls.borrow().as_slice(), ["dbus:org.foo /Bar baz"]);
    }

    #[test]
    fn moonlight_splits_value_and_passes_persisted_profile() {
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: Some("Q-12C".into()) };
        dispatch(&l, &p, &act("moonlight", "gaming\tCyberpunk 2077")).unwrap();
        assert_eq!(
            l.calls.borrow().as_slice(),
            ["moonlight:gaming/Cyberpunk 2077/Q-12C"]
        );
    }

    #[test]
    fn moonlight_without_profile_passes_none() {
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: None };
        dispatch(&l, &p, &act("moonlight", "gaming\tHalf-Life")).unwrap();
        assert_eq!(l.calls.borrow().as_slice(), ["moonlight:gaming/Half-Life/none"]);
    }

    #[test]
    fn moonlight_bad_value_is_rejected() {
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: None };
        let err = dispatch(&l, &p, &act("moonlight", "no-tab-here")).unwrap_err();
        assert!(matches!(err, BridgeError::Failed(_)));
    }

    #[test]
    fn moonlight_pair_routes_host_and_pin() {
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: None };
        dispatch(&l, &p, &act("moonlight_pair", "192.168.1.172\t0421")).unwrap();
        assert_eq!(
            l.calls.borrow().as_slice(),
            ["moonlight_pair:192.168.1.172/0421"]
        );
    }

    #[test]
    fn moonlight_pair_ignores_gpu_profile_store() {
        // Pairing is not a launch; a persisted profile must not leak into it.
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: Some("Q-24C".into()) };
        dispatch(&l, &p, &act("moonlight_pair", "gaming\t1234")).unwrap();
        assert_eq!(l.calls.borrow().as_slice(), ["moonlight_pair:gaming/1234"]);
    }

    #[test]
    fn moonlight_pair_bad_value_is_rejected() {
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: None };
        let err = dispatch(&l, &p, &act("moonlight_pair", "no-tab")).unwrap_err();
        assert!(matches!(err, BridgeError::Failed(_)));
    }

    #[test]
    fn play_video_is_rejected() {
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: None };
        let err = dispatch(&l, &p, &act("play_video", "http://x/stream")).unwrap_err();
        assert!(matches!(err, BridgeError::Unsupported(_)));
    }

    #[test]
    fn details_is_rejected() {
        // details opens the in-UI overlay; it is never a bridge launch.
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: None };
        let err = dispatch(&l, &p, &act("details", "item-123")).unwrap_err();
        assert!(matches!(err, BridgeError::Unsupported(_)));
    }

    #[test]
    fn unknown_type_is_rejected() {
        let l = FakeLauncher::default();
        let p = FakeProfiles { profile: None };
        let err = dispatch(&l, &p, &act("teleport", "x")).unwrap_err();
        assert!(matches!(err, BridgeError::Failed(_)));
    }
}
