use std::process::{Command, Stdio};

use home_player_shell_core::bridge::stream::moonlight_command;
use home_player_shell_core::bridge::{BridgeError, OsLauncher};

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
        .unwrap_or(false)
}

fn moonlight_process() -> Command {
    let argv = moonlight_command(on_path("moonlight"));
    let mut command = Command::new(argv[0]);
    command.args(&argv[1..]);
    command
}

/// Build the argv passed to the `moonlight` binary.
/// v1 semantics: `moonlight stream <vm_host> "<sunshine_app>"`.
/// The GPU slice profile now travels in the backend's claim, not the CLI.
///
/// System key combos are captured while the stream is fullscreen (always, on
/// the TV), so Meta+Space switches the gaming PC's keyboard layout instead of
/// KWin taking it. The remote's keys don't depend on KWin's shortcuts: the
/// shell reads them from evdev.
pub fn build_moonlight_args(vm_host: &str, sunshine_app: &str) -> Vec<String> {
    vec![
        "stream".to_string(),
        vm_host.to_string(),
        sunshine_app.to_string(),
        "--capture-system-keys".to_string(),
        "fullscreen".to_string(),
    ]
}

/// Build the argv for pairing: `moonlight pair <vm_host> --pin <pin>`.
/// Supplying the PIN is what removes the human step — without `--pin` Moonlight
/// generates its own and expects someone to type it into Sunshine's web UI.
pub fn build_moonlight_pair_args(vm_host: &str, pin: &str) -> Vec<String> {
    vec![
        "pair".to_string(),
        vm_host.to_string(),
        "--pin".to_string(),
        pin.to_string(),
    ]
}

#[derive(Debug, PartialEq, Eq)]
pub struct DbusCall {
    pub service: String,
    pub object_path: String,
    pub method: String,
    pub args: Vec<String>,
}

/// Parse the v1 dbus action value: "<service> <object_path> <method> [args...]".
pub fn parse_dbus_value(value: &str) -> Result<DbusCall, BridgeError> {
    let mut parts = value.split_whitespace();
    let service = parts
        .next()
        .ok_or_else(|| BridgeError::Failed("dbus: missing service".into()))?
        .to_string();
    let object_path = parts
        .next()
        .ok_or_else(|| BridgeError::Failed("dbus: missing object path".into()))?
        .to_string();
    let method = parts
        .next()
        .ok_or_else(|| BridgeError::Failed("dbus: missing method".into()))?
        .to_string();
    let args = parts.map(str::to_string).collect();
    Ok(DbusCall { service, object_path, method, args })
}

/// Parse an exec value into (program, args). Whitespace-split (v1 semantics).
pub fn parse_exec_value(value: &str) -> Result<(String, Vec<String>), BridgeError> {
    let mut parts = value.split_whitespace();
    let prog = parts
        .next()
        .ok_or_else(|| BridgeError::Failed("exec: empty command".into()))?
        .to_string();
    let args = parts.map(str::to_string).collect();
    Ok((prog, args))
}

pub struct SystemLauncher;

impl OsLauncher for SystemLauncher {
    fn exec(&self, value: &str) -> Result<(), BridgeError> {
        let (prog, args) = parse_exec_value(value)?;
        let mut command = Command::new(&prog);
        command.args(&args);
        // The Android launcher answers once the app has drawn; listen for it.
        let android = crate::android::is_launcher(&prog);
        if android {
            command.stdout(Stdio::piped());
        }
        let child = command
            .spawn()
            .map_err(|e| BridgeError::Failed(format!("exec {prog}: {e}")))?;
        crate::android::note_launch(&prog);
        if android {
            crate::android::watch(child, value.to_string());
        }
        Ok(())
    }

    fn dbus(&self, value: &str) -> Result<(), BridgeError> {
        let call = parse_dbus_value(value)?;
        // Delegate to gdbus for fire-and-forget method calls (no return value needed).
        let mut args = vec![
            "call".to_string(),
            "--session".to_string(),
            "--dest".to_string(),
            call.service,
            "--object-path".to_string(),
            call.object_path,
            "--method".to_string(),
            call.method,
        ];
        args.extend(call.args);
        Command::new("gdbus")
            .args(&args)
            .spawn()
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(format!("dbus: {e}")))
    }

    fn moonlight(&self, vm_host: &str, sunshine_app: &str) -> Result<(), BridgeError> {
        let args = build_moonlight_args(vm_host, sunshine_app);
        let child = moonlight_process()
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| BridgeError::Failed(format!("moonlight: {e}")))?;
        crate::stream::watch(child);
        Ok(())
    }

    fn moonlight_pair(&self, vm_host: &str, pin: &str) -> Result<(), BridgeError> {
        let args = build_moonlight_pair_args(vm_host, pin);
        moonlight_process()
            .args(&args)
            .spawn()
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(format!("moonlight pair: {e}")))
    }

    fn moonlight_paired(&self, vm_host: &str, sunshine_app: &str, pin: &str) -> Result<(), BridgeError> {
        let mut pair = moonlight_process()
            .args(build_moonlight_pair_args(vm_host, pin))
            .spawn()
            .map_err(|e| BridgeError::Failed(format!("moonlight pair: {e}")))?;
        let (vm_host, sunshine_app) = (vm_host.to_string(), sunshine_app.to_string());
        // Off the UI's thread: pairing takes a few seconds, and the stream may
        // only start once Sunshine has accepted this box.
        std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + PAIR_TIMEOUT;
            loop {
                match pair.try_wait() {
                    Ok(Some(status)) => {
                        if !status.success() {
                            eprintln!("moonlight pair exited {status}; streaming anyway");
                        }
                        break;
                    }
                    Ok(None) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                    _ => {
                        eprintln!("moonlight pair did not finish; streaming anyway");
                        let _ = pair.kill();
                        let _ = pair.wait();
                        break;
                    }
                }
            }
            if let Err(e) = SystemLauncher.moonlight(&vm_host, &sunshine_app) {
                eprintln!("{e:?}");
            }
        });
        Ok(())
    }
}

/// How long `moonlight pair` may take; the backend gives Sunshine 60 s.
const PAIR_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(70);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moonlight_args_are_stream_host_and_app_with_system_keys_captured() {
        assert_eq!(
            build_moonlight_args("gaming", "Cyberpunk 2077"),
            vec!["stream", "gaming", "Cyberpunk 2077", "--capture-system-keys", "fullscreen"]
        );
    }

    #[test]
    fn moonlight_pair_args_supply_the_pin() {
        assert_eq!(
            build_moonlight_pair_args("192.168.1.172", "0421"),
            vec!["pair", "192.168.1.172", "--pin", "0421"]
        );
    }

    #[test]
    fn parses_dbus_value_with_args() {
        let c = parse_dbus_value("org.kde.Foo /Bar org.kde.Foo.Run myapp").unwrap();
        assert_eq!(
            c,
            DbusCall {
                service: "org.kde.Foo".into(),
                object_path: "/Bar".into(),
                method: "org.kde.Foo.Run".into(),
                args: vec!["myapp".into()],
            }
        );
    }

    #[test]
    fn parses_dbus_value_no_args() {
        let c = parse_dbus_value("org.kde.Foo /Bar Quit").unwrap();
        assert!(c.args.is_empty());
    }

    #[test]
    fn dbus_value_missing_method_errors() {
        assert!(matches!(
            parse_dbus_value("org.kde.Foo /Bar").unwrap_err(),
            BridgeError::Failed(_)
        ));
    }

    #[test]
    fn parses_exec_value() {
        let (prog, args) = parse_exec_value("steam -bigpicture").unwrap();
        assert_eq!(prog, "steam");
        assert_eq!(args, vec!["-bigpicture"]);
    }

    #[test]
    fn exec_empty_errors() {
        assert!(matches!(
            parse_exec_value("   ").unwrap_err(),
            BridgeError::Failed(_)
        ));
    }
}
