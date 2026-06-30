use home_player_shell_core::input::InputEvent;

/// The seam between raw input device threads and the webview.
pub trait InputSink: Send + Sync {
    fn emit(&self, event: &InputEvent);
}

/// Build the JS that delivers an input event to the web UI.
/// Calls the EXACT global the web UI (Plan C) registers.
pub fn js_call(event: &InputEvent) -> String {
    format!("window.__HOMEPLAYER_INPUT__ && window.__HOMEPLAYER_INPUT__({});", event.to_json())
}

#[cfg(test)]
mod tests {
    use super::*;
    use home_player_shell_core::input::{Dir, Source};

    #[test]
    fn js_call_uses_exact_global_and_shape() {
        let e = InputEvent { dir: Dir::Select, source: Source::Gamepad };
        assert_eq!(
            js_call(&e),
            r#"window.__HOMEPLAYER_INPUT__ && window.__HOMEPLAYER_INPUT__({"dir":"select","source":"gamepad"});"#
        );
    }

    #[test]
    fn sink_receives_emitted_events() {
        use std::sync::Mutex;
        struct Collect(Mutex<Vec<String>>);
        impl InputSink for Collect {
            fn emit(&self, event: &InputEvent) {
                self.0.lock().unwrap().push(event.to_json());
            }
        }
        let sink = Collect(Mutex::new(Vec::new()));
        sink.emit(&InputEvent { dir: Dir::Up, source: Source::Cec });
        sink.emit(&InputEvent { dir: Dir::Back, source: Source::Cec });
        assert_eq!(
            *sink.0.lock().unwrap(),
            vec![
                r#"{"dir":"up","source":"cec"}"#.to_string(),
                r#"{"dir":"back","source":"cec"}"#.to_string(),
            ]
        );
    }
}
