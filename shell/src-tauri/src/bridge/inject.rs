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
    fn exposes_exactly_the_three_methods() {
        assert!(BRIDGE_JS.contains("capabilities"));
        assert!(BRIDGE_JS.contains("launch"));
        assert!(BRIDGE_JS.contains("showDesktop"));
        // The bridge object defines exactly three `name: function` entries
        // (capabilities, launch, showDesktop) — no fourth method hangs off it.
        assert_eq!(BRIDGE_JS.matches(": function").count(), 3);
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
        // Those two are the ONLY invoke targets in the script.
        assert_eq!(BRIDGE_JS.matches("getInvoke()(").count(), 2);
    }
}
