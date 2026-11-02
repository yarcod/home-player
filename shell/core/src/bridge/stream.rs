//! What a Moonlight process says about its stream.

/// A stream's life, as told to the web UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// Video is arriving, so Moonlight's window is showing something.
    Started,
    /// The process exited. `started` says whether a stream ever came up.
    Ended { code: Option<i32>, started: bool },
}

/// Moonlight logs this once the first video frames are on their way.
/// There is no stable interface for it: if the line changes, the UI's timeout
/// takes over, so this can only ever make the loading screen less precise.
pub fn line_means_started(line: &str) -> bool {
    line.contains("IDR frame request sent") || line.contains("Received first video packet")
}

/// The call that hands an event to the web UI.
pub fn stream_js_call(event: &StreamEvent) -> String {
    let payload = match event {
        StreamEvent::Started => r#"{"event":"started"}"#.to_string(),
        StreamEvent::Ended { code, started } => {
            let code = code.map_or("null".to_string(), |c| c.to_string());
            format!(r#"{{"event":"ended","code":{code},"started":{started}}}"#)
        }
    };
    format!("window.__HOMEPLAYER_STREAM__ && window.__HOMEPLAYER_STREAM__({payload})")
}

/// How to run Moonlight: its binary if on PATH, otherwise the Flatpak.
pub fn moonlight_command(on_path: bool) -> Vec<&'static str> {
    if on_path {
        vec!["moonlight"]
    } else {
        vec!["flatpak", "run", "com.moonlight_stream.Moonlight"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_frames_mean_started() {
        assert!(line_means_started("00:00:05 - SDL Info (0): IDR frame request sent"));
        assert!(!line_means_started("00:00:00 - Qt Info: Sent WoL packet"));
    }

    #[test]
    fn events_reach_the_exact_global() {
        assert_eq!(
            stream_js_call(&StreamEvent::Started),
            r#"window.__HOMEPLAYER_STREAM__ && window.__HOMEPLAYER_STREAM__({"event":"started"})"#
        );
        assert!(stream_js_call(&StreamEvent::Ended { code: Some(0), started: true })
            .contains(r#"{"event":"ended","code":0,"started":true}"#));
    }

    #[test]
    fn a_killed_process_has_no_code() {
        assert!(stream_js_call(&StreamEvent::Ended { code: None, started: false })
            .contains(r#""code":null,"started":false"#));
    }

    #[test]
    fn flatpak_is_the_fallback() {
        assert_eq!(moonlight_command(true), vec!["moonlight"]);
        assert_eq!(moonlight_command(false)[..2], ["flatpak", "run"]);
    }
}
