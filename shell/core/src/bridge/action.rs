use serde::Deserialize;

pub const CAPABILITIES: [&str; 5] = ["play_video", "exec", "dbus", "moonlight", "details"];

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Action {
    #[serde(rename = "type")]
    pub r#type: String,
    pub value: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_js_action_shape() {
        let json = r#"{"type":"exec","value":"steam"}"#;
        let a: Action = serde_json::from_str(json).unwrap();
        assert_eq!(a.r#type, "exec");
        assert_eq!(a.value, "steam");
    }

    #[test]
    fn capabilities_are_exact_vocabulary() {
        assert_eq!(CAPABILITIES, ["play_video", "exec", "dbus", "moonlight", "details"]);
    }

    #[test]
    fn deserializes_play_video_action() {
        let json = r#"{"type":"play_video","value":"http://jellyfin/stream/abc"}"#;
        let a: Action = serde_json::from_str(json).unwrap();
        assert_eq!(a.r#type, "play_video");
        assert_eq!(a.value, "http://jellyfin/stream/abc");
    }

    #[test]
    fn deserializes_moonlight_action() {
        let json = r#"{"type":"moonlight","value":"192.168.1.100|GameTitle"}"#;
        let a: Action = serde_json::from_str(json).unwrap();
        assert_eq!(a.r#type, "moonlight");
        assert_eq!(a.value, "192.168.1.100|GameTitle");
    }

    #[test]
    fn action_clone_and_eq() {
        let a = Action { r#type: "exec".to_string(), value: "steam".to_string() };
        let b = a.clone();
        assert_eq!(a, b);
    }
}
