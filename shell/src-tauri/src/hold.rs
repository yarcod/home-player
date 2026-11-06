//! Keep an app or stream that is opening out of sight until it is ready.
//!
//! A new Android or Moonlight window takes the screen and the remote the moment
//! it appears, and keeping the kiosk above it does not work: KWin puts an active
//! fullscreen window over keep-above ones. So a KWin script does it instead
//! (`scripts/kwin/homeplayerhold`). Armed, it keeps such windows invisible and hands
//! focus back to the kiosk; on reveal it shows them and brings them forward in
//! one frame. The kiosk never hides for this: a hidden kiosk does not come back
//! on the remote's Home. The script answers to global shortcuts, invoked here
//! over D-Bus.

use std::process::Command;

/// Hold new app and stream windows from now on.
pub const HOLD: &str = "HomePlayerHold";
/// Show what is held, bring it forward, and stop holding.
pub const REVEAL: &str = "HomePlayerReveal";
/// Stop holding without showing what is held, and keep out of sight whatever
/// still opens for a while after: the way back.
pub const RELEASE: &str = "HomePlayerRelease";

/// The `dbus-send` argv that invokes one of the script's shortcuts.
pub fn invoke_args(shortcut: &str) -> Vec<String> {
    vec![
        "--session".into(),
        "--print-reply".into(),
        // KWin answers at once; a caller should not wait long on a hung one.
        "--reply-timeout=2000".into(),
        "--dest=org.kde.kglobalaccel".into(),
        "/component/kwin".into(),
        "org.kde.kglobalaccel.Component.invokeShortcut".into(),
        format!("string:{shortcut}"),
    ]
}

/// Invoke a shortcut and wait for KWin's answer. Without KWin (a dev machine,
/// another compositor) this fails, and the launch simply goes ahead unheld.
pub fn invoke(shortcut: &str) -> Result<(), String> {
    let out = Command::new("dbus-send")
        .args(invoke_args(shortcut))
        .output()
        .map_err(|e| format!("{shortcut}: dbus-send: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{shortcut}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// [`invoke`], logging rather than returning a failure.
pub fn invoke_logged(shortcut: &str) -> Result<(), String> {
    invoke(shortcut).inspect_err(|e| eprintln!("hold: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invokes_the_named_kwin_shortcut() {
        let args = invoke_args(HOLD);
        assert_eq!(args.last().unwrap(), "string:HomePlayerHold");
        assert!(args.contains(&"/component/kwin".to_string()));
        assert!(args.contains(&"--print-reply".to_string()));
    }
}
