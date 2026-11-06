//! The kiosk's two windows: the homescreen, and an overlay that can come up
//! over anything — a game, the desktop, or the homescreen itself — for the
//! power menu and the in-game menu.
//!
//! Both load the same web UI; the overlay's is told which it is before its
//! page runs (`window.__HOMEPLAYER_VIEW__`), and which menu to show each time
//! it opens (`window.__HOMEPLAYER_OVERLAY__(mode)`).

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use home_player_shell_core::input::{Dir, InputEvent, Source};

use crate::input::forward::js_call;

pub const MAIN: &str = "main";
pub const OVERLAY: &str = "overlay";

/// What the overlay opens on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMode {
    Power,
    Game,
}

impl OverlayMode {
    pub fn as_str(self) -> &'static str {
        match self {
            OverlayMode::Power => "power",
            OverlayMode::Game => "game",
        }
    }
}

/// The JS that opens the overlay page on `mode`.
pub fn overlay_js(mode: OverlayMode) -> String {
    format!(
        "window.__HOMEPLAYER_OVERLAY__ && window.__HOMEPLAYER_OVERLAY__({:?});",
        mode.as_str()
    )
}

/// What runs in the overlay's page before anything else: the bridge, and
/// which view to mount.
pub fn overlay_init_script(bridge: &str) -> String {
    format!("window.__HOMEPLAYER_VIEW__ = \"overlay\";\n{bridge}")
}

/// Build the overlay hidden, so its page has loaded long before it is needed.
pub fn build_overlay(app: &tauri::App, bridge: &str) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, OVERLAY, WebviewUrl::App("index.html".into()))
        .title("Home Player overlay")
        .fullscreen(true)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .initialization_script(&overlay_init_script(bridge))
        .build()
}

pub fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(MAIN)
}

pub fn overlay_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(OVERLAY)
}

pub fn overlay_open(app: &AppHandle) -> bool {
    overlay_window(app).is_some_and(|w| w.is_visible().unwrap_or(false))
}

pub fn main_in_front(app: &AppHandle) -> bool {
    main_window(app).is_some_and(|w| w.is_focused().unwrap_or(false))
}

pub fn show_overlay(app: &AppHandle, mode: OverlayMode) {
    if let Some(w) = overlay_window(app) {
        let _ = w.eval(&overlay_js(mode));
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn hide_overlay(app: &AppHandle) {
    if let Some(w) = overlay_window(app) {
        let _ = w.hide();
    }
}

/// Bring the homescreen forward — from a game, the desktop or a menu — and
/// send it home.
pub fn go_home(app: &AppHandle) {
    hide_overlay(app);
    // Nothing that was opening may stay held out of sight, or turn up later.
    // Off this thread, which may be the UI's: KWin must not be able to stall it.
    std::thread::spawn(|| crate::hold::invoke_logged(crate::hold::RELEASE));
    crate::android::leave();
    if let Some(w) = main_window(app) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        let _ = w.eval(&js_call(&InputEvent { dir: Dir::Home, source: Source::Key }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_js_names_the_mode() {
        assert_eq!(
            overlay_js(OverlayMode::Power),
            r#"window.__HOMEPLAYER_OVERLAY__ && window.__HOMEPLAYER_OVERLAY__("power");"#
        );
        assert!(overlay_js(OverlayMode::Game).ends_with(r#"("game");"#));
    }

    #[test]
    fn overlay_page_knows_what_it_is_before_the_bridge_runs() {
        let s = overlay_init_script("/*bridge*/");
        assert!(s.starts_with("window.__HOMEPLAYER_VIEW__ = \"overlay\";"));
        assert!(s.ends_with("/*bridge*/"));
    }
}
