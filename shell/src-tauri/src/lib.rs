pub mod bridge;
pub mod commands;
pub mod input;
pub mod ipid;
pub mod ipid_real;
pub mod stream;

use std::sync::Arc;

use bridge::Bridge;
use commands::AppState;
use home_player_shell_core::input::Dir;
use input::{forward::js_call, InputEvent, InputSink};
use ipid::IpidTransport;

/// InputSink that evaluates window.__HOMEPLAYER_INPUT__(evt) on the main webview.
struct WebviewSink {
    app: tauri::AppHandle,
}

impl InputSink for WebviewSink {
    fn emit(&self, event: &InputEvent) {
        use tauri::Manager;
        if stream::is_live() {
            return;
        }
        if let Some(window) = self.app.get_webview_window("main") {
            // Home is also the way back after "Desktop" minimised the kiosk.
            if event.dir == Dir::Home {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
            let _ = window.eval(&js_call(event));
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
        ])
        .setup(move |app| {
            use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

            let handle = app.handle().clone();

            app.manage(AppState { bridge: bridge.clone() });

            // Resolve the backend base URL over IPID (logged; the web UI
            // is pointed at it / served from it per integration). The seam is
            // async (spec R9); drive it from Tauri's runtime inside setup.
            match tauri::async_runtime::block_on(transport.backend_base_url()) {
                Ok(base_url) => {
                    let _ = base_url; // base URL for /rows,/ws,/proxy,/stream
                }
                Err(e) => eprintln!("ipid resolve failed: {e}"),
            }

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

            // Start input device readers.
            let sink: Arc<dyn InputSink> = Arc::new(WebviewSink { app: handle.clone() });
            // evdev (gamepad) is Linux-only; Android uses its own input stack.
            #[cfg(target_os = "linux")]
            input::gamepad::spawn_gamepad_reader(sink.clone());
            // A remote's Home key, which must work while the kiosk is minimised.
            #[cfg(target_os = "linux")]
            input::remote::spawn_remote_reader(sink.clone());
            input::cec::spawn_cec_reader(sink);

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
