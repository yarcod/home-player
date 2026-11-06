mod android;
pub mod backend_http;
pub mod bridge;
pub mod commands;
pub mod hold;
pub mod input;
pub mod ipid;
pub mod ipid_real;
pub mod power;
pub mod resume;
pub mod stream;
pub mod windows;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bridge::Bridge;
use commands::AppState;
use home_player_shell_core::input::RemoteKey;
use input::{forward::js_call, InputEvent, InputSink};
use ipid::IpidTransport;

/// InputSink that evaluates window.__HOMEPLAYER_INPUT__(evt) on the webview
/// in front: the overlay while it is open, otherwise the homescreen.
struct WebviewSink {
    app: tauri::AppHandle,
}

impl InputSink for WebviewSink {
    fn emit(&self, event: &InputEvent) {
        use home_player_shell_core::input::Dir;
        // The overlay is the one thing that may take input over a stream.
        if windows::overlay_open(&self.app) {
            if let Some(window) = windows::overlay_window(&self.app) {
                let _ = window.eval(&js_call(event));
            }
            return;
        }
        if stream::is_live() {
            return;
        }
        // Home is also the way back after "Desktop" minimised the kiosk.
        if event.dir == Dir::Home {
            windows::go_home(&self.app);
            return;
        }
        if let Some(window) = windows::main_window(&self.app) {
            let _ = window.eval(&js_call(event));
        }
    }
}

/// The key that woke the box can arrive once it is up; the power key must not
/// then open the power menu over the screen you just woke.
const WAKE_GRACE: Duration = Duration::from_secs(5);

/// Held volume keys repeat at the keyboard's rate, far quicker than a receiver
/// over the network can step.
const VOLUME_EVERY: Duration = Duration::from_millis(150);

/// The receiver step a volume key asks for.
pub fn volume_step(key: RemoteKey) -> Option<&'static str> {
    match key {
        RemoteKey::VolumeUp => Some("up"),
        RemoteKey::VolumeDown => Some("down"),
        RemoteKey::Mute => Some("mute"),
        _ => None,
    }
}

/// What a remote key read past the webview does.
fn on_remote_key(app: &tauri::AppHandle, backend: &str, key: RemoteKey, last_volume: &Mutex<Option<Instant>>) {
    match key {
        RemoteKey::Home => windows::go_home(app),
        RemoteKey::RightClick => {
            if android::is_open() {
                windows::go_home(app);
            }
        }
        RemoteKey::Power => {
            if !resume::resumed_within(WAKE_GRACE) {
                windows::show_overlay(app, windows::OverlayMode::Power);
            }
        }
        RemoteKey::Menu => {
            // In front, the overlay and the homescreen hear Menu themselves:
            // the overlay closes, the homescreen opens its context menu. Only
            // over something else — a game, the desktop — is it ours to act on.
            if windows::overlay_open(app) {
                if !windows::overlay_window(app).is_some_and(|w| w.is_focused().unwrap_or(false)) {
                    windows::hide_overlay(app);
                }
            } else if !windows::main_in_front(app) {
                windows::show_overlay(app, windows::OverlayMode::Game);
            }
        }
        RemoteKey::VolumeUp | RemoteKey::VolumeDown | RemoteKey::Mute => {
            let mut last = last_volume.lock().unwrap();
            if last.is_some_and(|at| at.elapsed() < VOLUME_EVERY) && key != RemoteKey::Mute {
                return;
            }
            *last = Some(Instant::now());
            let step = volume_step(key).unwrap_or("up");
            backend_http::post_in_background(
                backend.to_string(),
                "/home-assistant/receiver/volume",
                format!(r#"{{"step":"{step}"}}"#),
            );
            // The receiver has no screen of its own here: show where it went.
            windows::flash_volume(app);
        }
    }
}

/// Shared builder hook (spec R2/R3). Desktop `run()` and Plan E's Android
/// entry point both call this, handing in their own `Bridge` + `IpidTransport`.
pub fn run_shell(bridge: Box<dyn Bridge>, transport: Box<dyn IpidTransport>) {
    let bridge: Arc<dyn Bridge> = Arc::from(bridge);
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::bridge_capabilities,
            commands::bridge_launch,
            commands::bridge_show_desktop,
            commands::bridge_hide_overlay,
            commands::bridge_ask_volume_limit,
            commands::bridge_go_home,
            commands::bridge_power,
            commands::bridge_hold_front,
            commands::bridge_reveal,
            commands::bridge_stop_stream,
            commands::bridge_leave_app,
        ])
        .setup(move |app| {
            use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

            let handle = app.handle().clone();

            app.manage(AppState { bridge: bridge.clone() });

            // Resolve the backend base URL over IPID, falling back to the
            // loopback default the web UI also uses. The shell itself calls
            // it for the receiver's volume and the TV's power. The seam is
            // async (spec R9); drive it from Tauri's runtime inside setup.
            let backend = match tauri::async_runtime::block_on(transport.backend_base_url()) {
                Ok(base_url) => base_url,
                Err(e) => {
                    eprintln!("ipid resolve failed: {e}");
                    backend_http::DEFAULT_BACKEND.to_string()
                }
            };

            // Create the main window programmatically so we can attach the
            // bridge initialization script BEFORE the page loads.  Using
            // initialization_script() guarantees window.__HOMEPLAYER_BRIDGE__
            // is defined before any web-UI scripts run, preventing the
            // browser-only stub from shadowing the native bridge.
            WebviewWindowBuilder::new(
                app,
                "main",
                WebviewUrl::App("index.html".into()),
            )
            .title("Home Player")
            .fullscreen(true)
            .decorations(false)
            .focused(true)
            .initialization_script(bridge::inject::bridge_init_script())
            .build()?;
            windows::build_overlay(app, &bridge::inject::bridge_init_script())?;

            let stream_handle = handle.clone();
            stream::set_listener(move |event| {
                use home_player_shell_core::bridge::stream::{stream_js_call, StreamEvent};
                if let Some(window) = stream_handle.get_webview_window("main") {
                    let _ = window.eval(&stream_js_call(&event));
                    // Moonlight's window is gone; give the remote back to the UI.
                    if matches!(event, StreamEvent::Ended { .. }) {
                        let _ = window.set_focus();
                    }
                }
            });

            let app_handle = handle.clone();
            android::set_listener(move |event, launch| {
                use home_player_shell_core::bridge::app_ready::app_js_call;
                if let Some(window) = app_handle.get_webview_window("main") {
                    let _ = window.eval(&app_js_call(&event, launch));
                }
            });

            // Start input device readers.
            let sink: Arc<dyn InputSink> = Arc::new(WebviewSink { app: handle.clone() });
            // evdev (gamepad) is Linux-only; Android uses its own input stack.
            #[cfg(target_os = "linux")]
            input::gamepad::spawn_gamepad_reader(sink.clone());
            input::cec::spawn_cec_reader(sink);

            // A remote's Home, Menu, Power and volume keys, which must work
            // whatever is in front.
            #[cfg(target_os = "linux")]
            {
                let app = handle.clone();
                let backend = backend.clone();
                let last_volume = Mutex::new(None);
                input::remote::spawn_remote_reader(Arc::new(move |key| {
                    on_remote_key(&app, &backend, key, &last_volume)
                }));
            }

            // The TV went off with the box; bring it back with it, unless the
            // box woke itself for the night update.
            let wake_backend = backend.clone();
            resume::watch(move || {
                if resume::waking_on_schedule() {
                    return;
                }
                backend_http::post_in_background(wake_backend.clone(), "/home-assistant/tv/on", String::new());
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running home-player-shell");
}

/// Desktop entry point: wires the DesktopBridge + RealIpidTransport.
pub fn run() {
    let bridge = bridge::select_bridge(); // DesktopBridge (system launcher only)

    // The home backend's DID:IP and the local ipid-ipc daemon endpoint.
    let backend_did =
        std::env::var("HOMEPLAYER_BACKEND_DID").unwrap_or_default();
    let daemon_endpoint = std::env::var("HOMEPLAYER_IPID_DAEMON")
        .unwrap_or_else(|_| "http://127.0.0.1:50051".to_string());

    // connect() is async (spec R9) and returns Err when the ipid-ipc daemon is
    // absent.  On Err, fall back to OfflineTransport so the kiosk always starts;
    // run_shell already handles Err from backend_base_url() gracefully and the
    // web UI uses its built-in default backend (http://127.0.0.1:9600).
    let transport: Box<dyn IpidTransport> = match tauri::async_runtime::block_on(
        ipid_real::RealIpidTransport::connect(&daemon_endpoint, &backend_did),
    ) {
        Ok(t) => Box::new(t),
        Err(e) => {
            eprintln!("ipid connect failed ({e}); starting kiosk with offline fallback");
            Box::new(ipid::OfflineTransport)
        }
    };
    run_shell(bridge, transport);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_keys_name_their_step() {
        assert_eq!(volume_step(RemoteKey::VolumeUp), Some("up"));
        assert_eq!(volume_step(RemoteKey::VolumeDown), Some("down"));
        assert_eq!(volume_step(RemoteKey::Mute), Some("mute"));
        assert_eq!(volume_step(RemoteKey::Power), None);
    }
}
