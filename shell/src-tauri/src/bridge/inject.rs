pub const BRIDGE_JS: &str = include_str!("bridge.js");

pub fn bridge_init_script() -> String {
    BRIDGE_JS.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defines_the_exact_bridge_global() {
        assert!(BRIDGE_JS.contains("window.__HOMEPLAYER_BRIDGE__"));
    }

    #[test]
    fn exposes_exactly_the_nine_methods() {
        for name in [
            "capabilities",
            "launch",
            "showDesktop",
            "hideOverlay",
            "goHome",
            "power",
            "holdFront",
            "reveal",
            "stopStream",
        ] {
            assert!(BRIDGE_JS.contains(&format!("{name}: function")), "{name}");
        }
        // No other method hangs off it.
        assert_eq!(BRIDGE_JS.matches(": function").count(), 9);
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
        assert!(BRIDGE_JS.contains("bridge_go_home"));
        assert!(BRIDGE_JS.contains("bridge_power"));
        assert!(BRIDGE_JS.contains("bridge_hold_front"));
        assert!(BRIDGE_JS.contains("bridge_reveal"));
        assert!(BRIDGE_JS.contains("bridge_stop_stream"));
        // Those are the ONLY invoke targets in the script.
        assert_eq!(BRIDGE_JS.matches("getInvoke()(").count(), 8);
    }
}
