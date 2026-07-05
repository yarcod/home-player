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
    fn exposes_exactly_the_two_methods() {
        assert!(BRIDGE_JS.contains("capabilities"));
        assert!(BRIDGE_JS.contains("launch"));
        // The bridge object defines exactly two `name: function` entries
        // (capabilities, launch) — no third method hangs off it.
        assert_eq!(BRIDGE_JS.matches(": function").count(), 2);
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
        // bridge_launch is the ONLY invoke target left in the script.
        assert_eq!(BRIDGE_JS.matches("getInvoke()(").count(), 1);
    }
}
