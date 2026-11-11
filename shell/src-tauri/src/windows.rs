//! The kiosk's two windows: the homescreen, and an overlay that can come up
//! over anything — a game, the desktop, or the homescreen itself — for the
//! power menu and the in-game menu.
//!
//! Both load the same web UI; the overlay's is told which it is before its
//! page runs (`window.__HOMEPLAYER_VIEW__`), and which menu to show each time
//! it opens (`window.__HOMEPLAYER_OVERLAY__(mode)`).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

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
    /// Only the volume bar, over a game or app that keeps its focus and input.
    Volume,
    /// "Louder than the safe limit?" — takes focus like the menus.
    Limit,
}

impl OverlayMode {
    pub fn as_str(self) -> &'static str {
        match self {
            OverlayMode::Power => "power",
            OverlayMode::Game => "game",
            OverlayMode::Volume => "volume",
            OverlayMode::Limit => "limit",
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

/// Whether a menu is up in the overlay. The volume bar alone does not count:
/// it takes no input, which stays with whatever is underneath.
pub fn overlay_open(app: &AppHandle) -> bool {
    !VOLUME_ONLY.load(Ordering::SeqCst)
        && overlay_window(app).is_some_and(|w| w.is_visible().unwrap_or(false))
}

/// The overlay is showing only the volume bar.
static VOLUME_ONLY: AtomicBool = AtomicBool::new(false);
/// Bumped by every volume press; the hide after the last one checks it.
static VOLUME_PRESSES: AtomicU64 = AtomicU64::new(0);
/// How long the bar stays over a game after the last volume press. The page
/// fades it out a little before this.
pub const VOLUME_SHOWN_FOR: Duration = Duration::from_millis(3_000);

/// Show the receiver's volume bar over whatever is in front. In front, the
/// homescreen draws its own, and a menu in the overlay shows it too, so only
/// a game, an app or the desktop needs the overlay brought up for it.
pub fn flash_volume(app: &AppHandle) {
    if main_in_front(app) || overlay_open(app) {
        return;
    }
    let Some(w) = overlay_window(app) else { return };
    if !VOLUME_ONLY.swap(true, Ordering::SeqCst) {
        // Neither focus nor clicks: the game keeps both.
        let _ = w.set_focusable(false);
        let _ = w.set_ignore_cursor_events(true);
        let _ = w.eval(&overlay_js(OverlayMode::Volume));
        let _ = w.show();
    }
    let press = VOLUME_PRESSES.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(VOLUME_SHOWN_FOR);
        if VOLUME_PRESSES.load(Ordering::SeqCst) == press && VOLUME_ONLY.load(Ordering::SeqCst) {
            hide_overlay(&app);
        }
    });
}

/// Make the overlay an ordinary window again after it showed only the bar.
fn leave_volume_only(w: &WebviewWindow) {
    if VOLUME_ONLY.swap(false, Ordering::SeqCst) {
        let _ = w.set_ignore_cursor_events(false);
        let _ = w.set_focusable(true);
    }
}

pub fn main_in_front(app: &AppHandle) -> bool {
    main_window(app).is_some_and(|w| w.is_focused().unwrap_or(false))
}

pub fn show_overlay(app: &AppHandle, mode: OverlayMode) {
    if let Some(w) = overlay_window(app) {
        leave_volume_only(&w);
        let _ = w.eval(&overlay_js(mode));
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn hide_overlay(app: &AppHandle) {
    if let Some(w) = overlay_window(app) {
        let _ = w.hide();
        leave_volume_only(&w);
    }
}

/// Bring the homescreen forward — from a game, the desktop or a menu — and
/// send it home.
pub fn go_home(app: &AppHandle) {
    crate::android::leave();
    bring_front(app);
    if let Some(w) = main_window(app) {
        let _ = w.eval(&js_call(&InputEvent { dir: Dir::Home, source: Source::Key }));
    }
}

/// Bring the homescreen forward over whatever is in front, as it is: a game
/// that has quit while its stream winds down behind it.
pub fn bring_front(app: &AppHandle) {
    hide_overlay(app);
    // Nothing that was opening may stay held out of sight, or turn up later.
    // After a reveal this only makes the homescreen the active window.
    // Off this thread, which may be the UI's: KWin must not be able to stall it.
    std::thread::spawn(|| crate::hold::invoke_logged(crate::hold::RELEASE));
    if let Some(w) = main_window(app) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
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
        assert!(overlay_js(OverlayMode::Volume).ends_with(r#"("volume");"#));
        assert!(overlay_js(OverlayMode::Limit).ends_with(r#"("limit");"#));
    }

    #[test]
    fn overlay_page_knows_what_it_is_before_the_bridge_runs() {
        let s = overlay_init_script("/*bridge*/");
        assert!(s.starts_with("window.__HOMEPLAYER_VIEW__ = \"overlay\";"));
        assert!(s.ends_with("/*bridge*/"));
    }
}
