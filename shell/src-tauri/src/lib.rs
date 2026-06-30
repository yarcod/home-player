pub mod bridge;
pub mod commands;
pub mod input;
pub mod ipid;
pub mod ipid_real;

use std::sync::Arc;

use bridge::Bridge;
use commands::AppState;
use input::{forward::js_call, InputEvent, InputSink};
use ipid::IpidTransport;

/// InputSink that evaluates window.__HOMEPLAYER_INPUT__(evt) on the main webview.
struct WebviewSink {
    app: tauri::AppHandle,
}

impl InputSink for WebviewSink {
    fn emit(&self, event: &InputEvent) {
        use tauri::Manager;
        if let Some(window) = self.app.get_webview_window("main") {
            let _ = window.eval(&js_call(event));
        }
    }
}

/// Shared builder hook (spec R2/R3). Desktop `run()` and Plan E's Android
/// entry point both call this, handing in their own `Bridge` + `IpidTransport`.
pub fn run_shell(bridge: Box<dyn Bridge>, transport: Box<dyn IpidTransport>) {
    let bridge: Arc<dyn Bridge> = Arc::from(bridge);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::bridge_capabilities,
            commands::bridge_launch,
            commands::bridge_pick_gpu_profile,
        ])
        .setup(move |app| {
            use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

            let handle = app.handle().clone();

            // Arm the GPU picker so DialogGpuPicker::pick() can open a dialog.
            // Must happen before any pick_gpu_profile command is dispatched.
            bridge::gpu_picker::set_app_handle(handle.clone());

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
            .resizable(false)
            .focused(true)
            .initialization_script(bridge::inject::bridge_init_script())
            .build()?;

            // Start input device readers.
            let sink: Arc<dyn InputSink> = Arc::new(WebviewSink { app: handle.clone() });
            // evdev (gamepad) is Linux-only; Android uses its own input stack.
            #[cfg(target_os = "linux")]
            input::gamepad::spawn_gamepad_reader(sink.clone());
            input::cec::spawn_cec_reader(sink);

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running home-player-shell");
}

/// Desktop entry point: wires the DesktopBridge + RealIpidTransport.
pub fn run() {
    let bridge = bridge::select_bridge(); // DesktopBridge w/ deferred-handle picker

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
