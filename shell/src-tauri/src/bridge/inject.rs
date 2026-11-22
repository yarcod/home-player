pub const BRIDGE_JS: &str = include_str!("bridge.js");

/// The init script line that tells the web UI how much motion to use.
/// Only `full` and `fades` are accepted (anything else injects nothing, so
/// the UI keeps its default); the value goes through serde_json so it is
/// always a well-formed JS string literal.
pub fn motion_snippet(value: Option<&str>) -> String {
    match value.map(str::trim) {
        Some(v @ ("full" | "fades")) => format!(
            "window.__HOMEPLAYER_MOTION__ = {};\n",
            serde_json::to_string(v).expect("a str always serialises")
        ),
        _ => String::new(),
    }
}

pub fn bridge_init_script() -> String {
    let motion = std::env::var("HOMEPLAYER_MOTION").ok();
    format!("{}{}", motion_snippet(motion.as_deref()), BRIDGE_JS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_flag_injected() {
        assert_eq!(
            motion_snippet(Some("fades")),
            "window.__HOMEPLAYER_MOTION__ = \"fades\";\n"
        );
        assert_eq!(
            motion_snippet(Some("full")),
            "window.__HOMEPLAYER_MOTION__ = \"full\";\n"
        );
        // Anything else, including hostile input, injects nothing.
        assert_eq!(motion_snippet(None), "");
        assert_eq!(motion_snippet(Some("\";alert(1)//")), "");
        assert_eq!(motion_snippet(Some("slow")), "");
    }

    #[test]
    fn defines_the_exact_bridge_global() {
        assert!(BRIDGE_JS.contains("window.__HOMEPLAYER_BRIDGE__"));
    }

    #[test]
    fn exposes_exactly_the_seventeen_methods() {
        for name in [
            "capabilities",
            "launch",
            "showDesktop",
            "hideOverlay",
            "askVolumeLimit",
            "goHome",
            "bringFront",
            "power",
            "holdFront",
            "reveal",
            "stopStream",
            "endStream",
            "leaveApp",
            "setRefresh",
            "openStore",
            "gamepads",
            "watchPads",
        ] {
            assert!(BRIDGE_JS.contains(&format!("{name}: function")), "{name}");
        }
        // No other method hangs off it.
        assert_eq!(BRIDGE_JS.matches(": function").count(), 17);
    }

    #[test]
    fn advertises_the_full_capability_vocabulary() {
        assert!(BRIDGE_JS.contains(r#""play_video""#));
        assert!(BRIDGE_JS.contains(r#""exec""#));
        assert!(BRIDGE_JS.contains(r#""dbus""#));
        assert!(BRIDGE_JS.contains(r#""moonlight""#));
        assert!(BRIDGE_JS.contains(r#""details""#));
    }

    #[test]
    fn delegates_to_the_named_tauri_commands() {
        assert!(BRIDGE_JS.contains("bridge_launch"));
        assert!(BRIDGE_JS.contains("bridge_show_desktop"));
        assert!(BRIDGE_JS.contains("bridge_hide_overlay"));
        assert!(BRIDGE_JS.contains("bridge_ask_volume_limit"));
        assert!(BRIDGE_JS.contains("bridge_go_home"));
        assert!(BRIDGE_JS.contains("bridge_bring_front"));
        assert!(BRIDGE_JS.contains("bridge_open_store"));
        assert!(BRIDGE_JS.contains("bridge_gamepads"));
        assert!(BRIDGE_JS.contains("bridge_watch_pads"));
        assert!(BRIDGE_JS.contains("bridge_power"));
        assert!(BRIDGE_JS.contains("bridge_hold_front"));
        assert!(BRIDGE_JS.contains("bridge_reveal"));
        assert!(BRIDGE_JS.contains("bridge_stop_stream"));
        assert!(BRIDGE_JS.contains("bridge_end_stream"));
        assert!(BRIDGE_JS.contains("bridge_leave_app"));
        assert!(BRIDGE_JS.contains("bridge_set_refresh"));
        // Those are the ONLY invoke targets in the script.
        assert_eq!(BRIDGE_JS.matches("getInvoke()(").count(), 16);
    }
}
