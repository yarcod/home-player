use std::sync::Arc;

use home_player_shell_core::input::mapping::map_cec;
use home_player_shell_core::input::{InputEvent, Source};

use crate::input::InputSink;

/// Translate a libcec user-control keycode into a tagged InputEvent.
/// This is always compiled (no feature gate) so it can be unit-tested without
/// a CEC adapter present.
pub fn classify_cec(keycode: u8) -> Option<InputEvent> {
    map_cec(keycode).map(|dir| InputEvent { dir, source: Source::Cec })
}

/// Initialise libcec and forward directional key presses to the sink.
/// Compiled only when the `cec` feature is enabled (libcec present).
/// The adapter init may silently fail when no CEC hardware is attached;
/// the thread then exits cleanly.
#[cfg(feature = "cec")]
pub fn spawn_cec_reader(sink: Arc<dyn InputSink>) {
    use cec_rs::{CecConnectionCfgBuilder, CecDeviceType, CecDeviceTypeVec, CecKeypress};

    std::thread::spawn(move || {
        let sink_cb = Arc::clone(&sink);
        let cfg = CecConnectionCfgBuilder::default()
            .device_name("HomePlayer".to_string())
            .device_types(CecDeviceTypeVec::new(CecDeviceType::PlaybackDevice))
            .key_press_callback(Box::new(move |kp: CecKeypress| {
                // kp.keycode is CecUserControlCode; .repr() gives the raw i32 value.
                if let Some(ev) = classify_cec(kp.keycode.repr() as u8) {
                    sink_cb.emit(&ev);
                }
            }))
            .build()
            .expect("cec config");
        // open() autodetects the adapter when port is None.
        // Returns Err(NoAdapterFound) / Err(AdapterOpenFailed) when no hardware —
        // we log and exit the thread rather than crashing.
        match cfg.open() {
            Ok(_conn) => {
                // Keep the connection alive (callbacks fire from libcec's thread).
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(3600));
                }
            }
            Err(e) => {
                eprintln!("cec: adapter not available ({:?}), CEC input disabled", e);
            }
        }
    });
}

/// No-op stub when libcec is unavailable (default build).
#[cfg(not(feature = "cec"))]
pub fn spawn_cec_reader(_sink: Arc<dyn InputSink>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use home_player_shell_core::input::Dir;

    #[test]
    fn classify_cec_tags_source_and_dir() {
        let ev = classify_cec(0x01).unwrap(); // CEC_UP
        assert_eq!(ev.dir, Dir::Up);
        assert_eq!(ev.source, Source::Cec);
    }

    #[test]
    fn classify_cec_select() {
        assert_eq!(classify_cec(0x00).unwrap().dir, Dir::Select); // CEC_SELECT
    }

    #[test]
    fn classify_cec_down() {
        assert_eq!(classify_cec(0x02).unwrap().dir, Dir::Down); // CEC_DOWN
    }

    #[test]
    fn classify_cec_left() {
        assert_eq!(classify_cec(0x03).unwrap().dir, Dir::Left); // CEC_LEFT
    }

    #[test]
    fn classify_cec_right() {
        assert_eq!(classify_cec(0x04).unwrap().dir, Dir::Right); // CEC_RIGHT
    }

    #[test]
    fn classify_cec_back() {
        assert_eq!(classify_cec(0x0D).unwrap().dir, Dir::Back); // CEC_EXIT
    }

    #[test]
    fn classify_cec_info() {
        assert_eq!(classify_cec(0x35).unwrap().dir, Dir::Info); // CEC_DISPLAY_INFORMATION
    }

    #[test]
    fn classify_cec_unknown_is_none() {
        assert!(classify_cec(0xAB).is_none());
    }

    #[test]
    fn classify_cec_callback_translation() {
        // Verify the callback→sink path by testing classify_cec against all
        // mapped codes that the live callback would receive via kp.keycode.repr() as u8.
        use home_player_shell_core::input::mapping::{
            CEC_DOWN, CEC_EXIT, CEC_LEFT, CEC_RIGHT, CEC_SELECT, CEC_UP,
        };
        for &(code, expected_dir) in &[
            (CEC_SELECT, Dir::Select),
            (CEC_UP, Dir::Up),
            (CEC_DOWN, Dir::Down),
            (CEC_LEFT, Dir::Left),
            (CEC_RIGHT, Dir::Right),
            (CEC_EXIT, Dir::Back),
        ] {
            let ev = classify_cec(code).expect("should map");
            assert_eq!(ev.dir, expected_dir);
            assert_eq!(ev.source, Source::Cec);
        }
    }
}
