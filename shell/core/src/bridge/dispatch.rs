use crate::bridge::{Action, BridgeError, OsLauncher};

/// Route a non-video action to the right OS launcher call.
pub fn dispatch(launcher: &dyn OsLauncher, action: &Action) -> Result<(), BridgeError> {
    match action.r#type.as_str() {
        // play_video and details are handled in the web UI, never via the bridge.
        "play_video" | "details" => Err(BridgeError::Unsupported(format!(
            "{} is handled in-app, not via the bridge",
            action.r#type
        ))),
        "exec" => launcher.exec(&action.value),
        "dbus" => launcher.dbus(&action.value),
        "moonlight" => {
            // '<vm_host>\t<sunshine_app>', with '\t<pin>' when this box has to
            // pair with Sunshine first.
            let mut parts = action.value.splitn(3, '\t');
            let (Some(vm_host), Some(sunshine_app)) = (parts.next(), parts.next()) else {
                return Err(BridgeError::Failed(
                    "moonlight value must be '<vm_host>\\t<sunshine_app>[\\t<pin>]'".into(),
                ));
            };
            match parts.next() {
                Some(pin) => launcher.moonlight_paired(vm_host, sunshine_app, pin),
                None => launcher.moonlight(vm_host, sunshine_app),
            }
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
        fn moonlight(&self, vm_host: &str, sunshine_app: &str) -> Result<(), BridgeError> {
            self.calls
                .borrow_mut()
                .push(format!("moonlight:{vm_host}/{sunshine_app}"));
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

    fn act(t: &str, v: &str) -> Action {
        Action { r#type: t.into(), value: v.into() }
    }

    #[test]
    fn exec_routes_to_launcher_exec() {
        let l = FakeLauncher::default();
        dispatch(&l, &act("exec", "steam")).unwrap();
        assert_eq!(l.calls.borrow().as_slice(), ["exec:steam"]);
    }

    #[test]
    fn dbus_routes_to_launcher_dbus() {
        let l = FakeLauncher::default();
        dispatch(&l, &act("dbus", "org.foo /Bar baz")).unwrap();
        assert_eq!(l.calls.borrow().as_slice(), ["dbus:org.foo /Bar baz"]);
    }

    #[test]
    fn moonlight_with_a_pin_pairs_first_then_streams() {
        let l = FakeLauncher::default();
        dispatch(&l, &act("moonlight", "gaming\tElden Ring\t0421")).unwrap();
        assert_eq!(
            l.calls.borrow().as_slice(),
            ["moonlight_pair:gaming/0421", "moonlight:gaming/Elden Ring"]
        );
    }

    #[test]
    fn moonlight_splits_value_and_passes_host_and_app_only() {
        let l = FakeLauncher::default();
        dispatch(&l, &act("moonlight", "gaming\tCyberpunk 2077")).unwrap();
        assert_eq!(
            l.calls.borrow().as_slice(),
            ["moonlight:gaming/Cyberpunk 2077"]
        );
    }

    #[test]
    fn moonlight_bad_value_is_rejected() {
        let l = FakeLauncher::default();
        let err = dispatch(&l, &act("moonlight", "no-tab-here")).unwrap_err();
        assert!(matches!(err, BridgeError::Failed(_)));
    }

    #[test]
    fn moonlight_pair_routes_host_and_pin() {
        let l = FakeLauncher::default();
        dispatch(&l, &act("moonlight_pair", "192.168.1.172\t0421")).unwrap();
        assert_eq!(
            l.calls.borrow().as_slice(),
            ["moonlight_pair:192.168.1.172/0421"]
        );
    }

    #[test]
    fn moonlight_pair_bad_value_is_rejected() {
        let l = FakeLauncher::default();
        let err = dispatch(&l, &act("moonlight_pair", "no-tab")).unwrap_err();
        assert!(matches!(err, BridgeError::Failed(_)));
    }

    #[test]
    fn play_video_is_rejected() {
        let l = FakeLauncher::default();
        let err = dispatch(&l, &act("play_video", "http://x/stream")).unwrap_err();
        assert!(matches!(err, BridgeError::Unsupported(_)));
    }

    #[test]
    fn details_is_rejected() {
        // details opens the in-UI overlay; it is never a bridge launch.
        let l = FakeLauncher::default();
        let err = dispatch(&l, &act("details", "item-123")).unwrap_err();
        assert!(matches!(err, BridgeError::Unsupported(_)));
    }

    #[test]
    fn unknown_type_is_rejected() {
        let l = FakeLauncher::default();
        let err = dispatch(&l, &act("teleport", "x")).unwrap_err();
        assert!(matches!(err, BridgeError::Failed(_)));
    }
}
