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
    /// "Godnatt?" — an evening Power tap asks before the box sleeps.
    Goodnight,
}

impl OverlayMode {
    pub fn as_str(self) -> &'static str {
        match self {
            OverlayMode::Power => "power",
            OverlayMode::Game => "game",
            OverlayMode::Volume => "volume",
            OverlayMode::Limit => "limit",
            OverlayMode::Goodnight => "goodnight",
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

/// Whether the overlay is up on the Godnatt prompt: a second Power tap then
/// chooses its focused button instead of sleeping.
pub fn goodnight_open(app: &AppHandle) -> bool {
    GOODNIGHT.load(Ordering::SeqCst) && overlay_open(app)
}

/// The JS that has the Godnatt prompt take a second Power tap: the focused
/// button, if it is the prompt's (its primary otherwise). Answers what it did,
/// so the shell can sleep itself when no prompt is there to choose: the page
/// not loaded, panicked or reloading would leave every tap clicking <body>.
pub const CHOOSE_JS: &str = r#"(function () {
  var p = document.querySelector('[data-testid="goodnight"]');
  if (p) {
    var a = document.activeElement;
    var b = a && p.contains(a) && a.tagName === "BUTTON" ? a : p.querySelector("[data-primary]");
    if (b) { b.click(); return "clicked"; }
  }
  if (document.querySelector(".system-overlay .system-busy")) return "busy";
  return "none";
})()"#;

/// Whether the overlay's page has its hook: whether it can show a prompt.
const PAGE_READY_JS: &str = r#"typeof window.__HOMEPLAYER_OVERLAY__ === "function" ? "ready" : "none""#;

/// How long the shell waits for the overlay's page to answer. Off the UI
/// thread, and a loopback page answers in milliseconds; a page that does not
/// is treated as absent, so Power never waits on it for long.
pub const PAGE_ANSWER_WAIT: Duration = Duration::from_millis(500);

/// Run `js` in the overlay's page and wait up to `wait` for its answer (JSON).
/// None with no overlay window, or no answer in time. Blocks: call it off the
/// UI thread, which delivers the answer.
fn overlay_answer(app: &AppHandle, js: &str, wait: Duration) -> Option<String> {
    let w = overlay_window(app)?;
    let (tx, rx) = std::sync::mpsc::channel();
    w.eval_with_callback(js, move |answer| {
        let _ = tx.send(answer);
    })
    .ok()?;
    rx.recv_timeout(wait).ok()
}

/// Whether the overlay window exists and its page can show a prompt.
pub fn overlay_page_ready(app: &AppHandle) -> bool {
    overlay_answer(app, PAGE_READY_JS, PAGE_ANSWER_WAIT).is_some_and(|a| a.trim() == r#""ready""#)
}

/// Have the Godnatt prompt take a second tap; what the page answered.
pub fn choose_in_overlay(app: &AppHandle) -> Option<String> {
    overlay_answer(app, CHOOSE_JS, PAGE_ANSWER_WAIT)
}

/// Has the overlay's page put down whatever it shows: not a mode it knows.
const CLOSE_PAGE_JS: &str = "window.__HOMEPLAYER_OVERLAY__ && window.__HOMEPLAYER_OVERLAY__(\"closed\");";

/// The overlay was last opened on the Godnatt prompt.
static GOODNIGHT: AtomicBool = AtomicBool::new(false);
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
        let _ = w.eval(&overlay_js(OverlayMode::Volume));
        let _ = w.show();
        // Only after show: the overlay is built hidden, and until it is first
        // shown GTK has no window to make click-through. tao unwraps that
        // window, so asking earlier aborts the whole shell (and its stream)
        // on the first volume press over a game. Requests run in order, so
        // this one finds the window show has just made.
        let _ = w.set_ignore_cursor_events(true);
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
        GOODNIGHT.store(mode == OverlayMode::Goodnight, Ordering::SeqCst);
        leave_volume_only(&w);
        let _ = w.eval(&overlay_js(mode));
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn hide_overlay(app: &AppHandle) {
    let was_goodnight = GOODNIGHT.swap(false, Ordering::SeqCst);
    if let Some(w) = overlay_window(app) {
        if was_goodnight {
            // Hidden from here (Home, a game coming forward), the prompt is
            // closed too: its "Bara sov" timer must not sleep the box unseen.
            let _ = w.eval(CLOSE_PAGE_JS);
        }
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

/// The JS that has the homescreen open a store's library, as its own
/// open-store does, so the stream after a game quits is the library's.
pub fn open_store_js(source: &str) -> String {
    format!(
        "window.__HOMEPLAYER_OPEN_STORE__ && window.__HOMEPLAYER_OPEN_STORE__({});",
        serde_json::to_string(source).expect("a str always serialises")
    )
}

/// How long the game's stream gets to wind down before its library opens anyway.
const STREAM_GONE_WITHIN: Duration = Duration::from_secs(5);

/// From the in-game menu, once the game has been quit: end its stream, and
/// when it has gone bring the homescreen forward and have it open `source`'s
/// library. Waiting keeps the old stream's end from being taken for the
/// library's. Off the caller's thread, as the wait may take seconds.
pub fn open_store(app: &AppHandle, source: String) {
    let app = app.clone();
    std::thread::spawn(move || {
        crate::stream::end();
        if !crate::stream::wait_gone(STREAM_GONE_WITHIN) {
            eprintln!("open store: the game's stream had not ended; opening {source} anyway");
        }
        bring_front(&app);
        if let Some(w) = main_window(&app) {
            let _ = w.eval(&open_store_js(&source));
        }
    });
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
        assert!(overlay_js(OverlayMode::Goodnight).ends_with(r#"("goodnight");"#));
    }

    #[test]
    fn open_store_js_names_the_store_as_a_string() {
        assert_eq!(
            open_store_js("steam"),
            r#"window.__HOMEPLAYER_OPEN_STORE__ && window.__HOMEPLAYER_OPEN_STORE__("steam");"#
        );
        // Whatever the page sends stays a string.
        assert!(open_store_js("\");alert(1)//").contains(r#"("\");alert(1)//")"#));
    }

    #[test]
    fn overlay_page_knows_what_it_is_before_the_bridge_runs() {
        let s = overlay_init_script("/*bridge*/");
        assert!(s.starts_with("window.__HOMEPLAYER_VIEW__ = \"overlay\";"));
        assert!(s.ends_with("/*bridge*/"));
    }
}
