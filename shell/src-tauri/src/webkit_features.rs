//! WebKit features the shell turns off in its webviews.
//!
//! Threaded scrolling: when a page scroll starts (every remote press that moves
//! focus to another row scrolls), WebKit's scrolling thread and the page's own
//! drawing disagree for a frame or two, and the screen shows the page at the
//! wrong scroll position, the fixed rail included, before it snaps back. On the
//! TV this reads as cards reversing their focus change, the background
//! blinking and the rail popping. Measured 2026-11-12 in WebKitGTK under a GPU
//! compositor: 23 such frames over 6 runs with it on, none over 5 runs with it
//! off. Scrolling then runs on the page's thread and still keeps 60 fps
//! (median 17 ms between frames while scrolling, the same as with it on).
//!
//! `HOMEPLAYER_THREADED_SCROLLING=1` in the service environment keeps WebKit's
//! default, to compare on the TV.

/// Features turned off, by WebKit's identifier.
pub const OFF: [&str; 3] = ["ThreadedScrolling", "AsyncFrameScrolling", "AsyncOverflowScrolling"];

/// Which of `features` (identifier, currently enabled) need turning off.
pub fn to_turn_off<'a>(features: &[(&'a str, bool)]) -> Vec<&'a str> {
    features
        .iter()
        .filter(|(id, on)| *on && OFF.contains(id))
        .map(|(id, _)| *id)
        .collect()
}

/// Whether the environment asks to keep WebKit's threaded scrolling.
pub fn keep_threaded(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

/// Turn the features off in `window`'s webview and reload its page if any was
/// on: WebKit decides how a page scrolls when it creates it, and Tauri offers
/// no way in before the first page is created on Linux.
#[cfg(target_os = "linux")]
pub fn apply<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) {
    if keep_threaded(std::env::var("HOMEPLAYER_THREADED_SCROLLING").ok().as_deref()) {
        eprintln!("webkit: keeping threaded scrolling (HOMEPLAYER_THREADED_SCROLLING=1)");
        return;
    }
    let label = window.label().to_string();
    let _ = window.with_webview(move |wv| {
        use webkit2gtk::glib::object::ObjectType;
        use webkit2gtk::WebViewExt;
        let view = wv.inner();
        let Some(settings) = view.settings() else {
            return;
        };
        // SAFETY: `settings` is a live WebKitSettings for the duration of the
        // call; the feature list is released before returning.
        let changed = unsafe { ffi::turn_off(settings.as_ptr().cast()) };
        if !changed.is_empty() {
            eprintln!("webkit: {label}: turned off {}", changed.join(", "));
            view.reload();
        }
    });
}

#[cfg(target_os = "linux")]
mod ffi {
    use std::ffi::{c_char, c_int, c_void, CStr};

    // WebKitGTK ≥ 2.42. The webkit2gtk crate the shell builds with has no
    // bindings for the feature API yet.
    #[link(name = "webkit2gtk-4.1")]
    extern "C" {
        fn webkit_settings_get_all_features() -> *mut c_void;
        fn webkit_feature_list_get_length(list: *mut c_void) -> usize;
        fn webkit_feature_list_get(list: *mut c_void, index: usize) -> *mut c_void;
        fn webkit_feature_list_unref(list: *mut c_void);
        fn webkit_feature_get_identifier(feature: *mut c_void) -> *const c_char;
        fn webkit_settings_get_feature_enabled(settings: *mut c_void, feature: *mut c_void) -> c_int;
        fn webkit_settings_set_feature_enabled(settings: *mut c_void, feature: *mut c_void, enabled: c_int);
    }

    /// Turn off every feature in [`super::OFF`] that is on; returns those changed.
    pub unsafe fn turn_off(settings: *mut c_void) -> Vec<String> {
        let list = webkit_settings_get_all_features();
        if list.is_null() {
            return Vec::new();
        }
        let mut found = Vec::new();
        for i in 0..webkit_feature_list_get_length(list) {
            let feature = webkit_feature_list_get(list, i);
            let id = webkit_feature_get_identifier(feature);
            if feature.is_null() || id.is_null() {
                continue;
            }
            let id = CStr::from_ptr(id).to_string_lossy().into_owned();
            let on = webkit_settings_get_feature_enabled(settings, feature) != 0;
            found.push((id, on, feature));
        }
        let pairs: Vec<(&str, bool)> = found.iter().map(|(id, on, _)| (id.as_str(), *on)).collect();
        let off: Vec<String> = super::to_turn_off(&pairs).into_iter().map(String::from).collect();
        for (id, _, feature) in &found {
            if off.contains(id) {
                webkit_settings_set_feature_enabled(settings, *feature, 0);
            }
        }
        webkit_feature_list_unref(list);
        off
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_scrolling_features_that_are_on_are_turned_off() {
        let features = [
            ("ThreadedScrolling", true),
            ("AsyncFrameScrolling", false),
            ("AsyncOverflowScrolling", true),
            ("AcceleratedCompositing", true),
        ];
        assert_eq!(to_turn_off(&features), vec!["ThreadedScrolling", "AsyncOverflowScrolling"]);
    }

    #[test]
    fn nothing_to_do_when_all_are_already_off() {
        assert!(to_turn_off(&[("ThreadedScrolling", false)]).is_empty());
    }

    #[test]
    fn threaded_scrolling_is_kept_only_when_asked_with_1() {
        assert!(keep_threaded(Some("1")));
        assert!(keep_threaded(Some(" 1\n")));
        assert!(!keep_threaded(Some("0")));
        assert!(!keep_threaded(Some("")));
        assert!(!keep_threaded(None));
    }
}
