use std::process::Command;

use home_player_shell_core::bridge::{BridgeError, OsLauncher};

/// Build the argv passed to the `moonlight` binary.
/// v1 semantics: `moonlight stream <vm_host> "<sunshine_app>"`,
/// with `--gpu-profile <profile>` appended when a profile is chosen.
pub fn build_moonlight_args(
    vm_host: &str,
    sunshine_app: &str,
    gpu_profile: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "stream".to_string(),
        vm_host.to_string(),
        sunshine_app.to_string(),
    ];
    if let Some(profile) = gpu_profile {
        args.push("--gpu-profile".to_string());
        args.push(profile.to_string());
    }
    args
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
        Command::new(&prog)
            .args(&args)
            .spawn()
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(format!("exec {prog}: {e}")))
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

    fn moonlight(
        &self,
        vm_host: &str,
        sunshine_app: &str,
        gpu_profile: Option<&str>,
    ) -> Result<(), BridgeError> {
        let args = build_moonlight_args(vm_host, sunshine_app, gpu_profile);
        Command::new("moonlight")
            .args(&args)
            .spawn()
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(format!("moonlight: {e}")))
    }

    fn moonlight_pair(&self, vm_host: &str, pin: &str) -> Result<(), BridgeError> {
        let args = build_moonlight_pair_args(vm_host, pin);
        Command::new("moonlight")
            .args(&args)
            .spawn()
            .map(|_| ())
            .map_err(|e| BridgeError::Failed(format!("moonlight pair: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moonlight_args_without_profile() {
        assert_eq!(
            build_moonlight_args("gaming", "Cyberpunk 2077", None),
            vec!["stream", "gaming", "Cyberpunk 2077"]
        );
    }

    #[test]
    fn moonlight_args_with_profile() {
        assert_eq!(
            build_moonlight_args("gaming", "Doom", Some("Q-24C")),
            vec!["stream", "gaming", "Doom", "--gpu-profile", "Q-24C"]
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
