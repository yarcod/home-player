mod android;
pub mod backend_http;
pub mod bridge;
pub mod commands;
pub mod hold;
pub mod input;
pub mod ipid;
pub mod ipid_real;
pub mod power;
pub mod refresh;
pub mod resume;
pub mod stream;
pub mod webkit_features;
pub mod windows;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bridge::Bridge;
use commands::AppState;
use home_player_shell_core::input::RemoteKey;
use home_player_shell_core::tv::{
    self as tv, choose_falls_through, key_acts, picture_wait, sleep_tap, tap_action, wait_for_tv_on, PowerButton, PowerPress, SleepTap,
    Tap, TvAnswer, TvState, TvWake, LONG_PRESS,
};
#[cfg(target_os = "linux")]
use input::remote::RemoteEvent;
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

/// Hands the devices' events to the homescreen, whose launch screen tests
/// them. Not to the overlay; what's done on them only while that screen
/// watches and no stream is up (see `event_wanted`).
#[cfg(target_os = "linux")]
struct PadWebSink {
    app: tauri::AppHandle,
}

#[cfg(target_os = "linux")]
impl input::gamepad::PadSink for PadWebSink {
    fn emit(&self, event: &home_player_shell_core::input::pads::PadEvent) {
        use home_player_shell_core::input::pads::{event_wanted, pad_js_call};
        if !event_wanted(event, input::gamepad::watching(), stream::is_live()) {
            return;
        }
        if let Some(window) = windows::main_window(&self.app) {
            let _ = window.eval(&pad_js_call(event));
        }
    }
}

/// A second press right after a wake is someone who cannot see a picture yet;
/// the power key must not then put the box straight back to sleep, or open the
/// power menu over the screen just woken.
const WAKE_GRACE: Duration = Duration::from_secs(5);

/// Held volume keys repeat at the keyboard's rate, far quicker than a receiver
/// over the network can step.
const VOLUME_EVERY: Duration = Duration::from_millis(150);

/// How long a tap of Power waits for the TV to go off before the box sleeps.
/// CEC answers in a fraction of a second; a TV that does not answer is no
/// reason to stay awake.
const TV_OFF_WAIT: Duration = Duration::from_secs(3);

/// How long a key waits to hear whether the TV is on before acting as if
/// nobody knows. The TV answers over CEC in ~120 ms.
const TV_STATE_WAIT: Duration = Duration::from_secs(1);

/// How often, and how many times, to look for the TV's picture after it took
/// the request: the Philips needs about 12 s from standby.
const TV_ON_LOOK_EVERY: Duration = Duration::from_millis(500);
const TV_ON_LOOKS: u32 = 30;

const TV_STATE: &str = "/home-assistant/tv";
const TV_ON: &str = "/home-assistant/tv/on";
const TV_OFF: &str = "/home-assistant/tv/off";
/// Whether it is the evening window, for the Godnatt prompt on a Power tap.
const EVENING: &str = "/home/evening";
/// A tap must still feel like a tap: a backend that takes longer sleeps as ever.
const EVENING_WAIT: Duration = Duration::from_secs(1);

/// The receiver step a volume key asks for.
pub fn volume_step(key: RemoteKey) -> Option<&'static str> {
    match key {
        RemoteKey::VolumeUp => Some("up"),
        RemoteKey::VolumeDown => Some("down"),
        RemoteKey::Mute => Some("mute"),
        _ => None,
    }
}

/// How the backend's answer to "TV on" reads.
pub fn tv_answer(status: Result<u16, String>) -> TvAnswer {
    match status {
        Ok(code) if (200..300).contains(&code) => TvAnswer::On,
        Ok(404) => TvAnswer::NoTv,
        Ok(code) => {
            eprintln!("POST {TV_ON}: backend answered {code}");
            TvAnswer::Failed
        }
        Err(e) => {
            eprintln!("POST {TV_ON}: {e}");
            TvAnswer::Failed
        }
    }
}

/// Whether it is the evening window, as the backend says within a second;
/// None when it cannot say (unreachable, or evening lights not configured).
fn evening_in_window(backend: &str) -> Option<bool> {
    match backend_http::get_within(backend, EVENING, EVENING_WAIT) {
        Ok((200, body)) => tv::evening_in_window(&body),
        Ok((404, _)) => None,
        Ok((code, _)) => {
            eprintln!("GET {EVENING}: backend answered {code}");
            None
        }
        Err(e) => {
            eprintln!("GET {EVENING}: {e}");
            None
        }
    }
}

/// The TV's power state from the backend; unknown when it cannot say in time.
fn tv_state(backend: &str) -> TvState {
    match backend_http::get_within(backend, TV_STATE, TV_STATE_WAIT) {
        Ok((200, body)) => TvState::from_body(&body),
        Ok((code, _)) => {
            eprintln!("GET {TV_STATE}: backend answered {code}");
            TvState::Unknown
        }
        Err(e) => {
            eprintln!("{e}");
            TvState::Unknown
        }
    }
}

/// Where the remote's voice key goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceRoute {
    /// The web UI listens: it calls the backend itself.
    Web,
    /// The shell records and types into the Android app.
    Android,
    /// A stream or game is in front: not ours.
    Ignore,
}

pub fn voice_route(main_in_front: bool, android_open: bool) -> VoiceRoute {
    if main_in_front {
        VoiceRoute::Web
    } else if android_open {
        VoiceRoute::Android
    } else {
        VoiceRoute::Ignore
    }
}

const VOICE_START: &str = "/voice/start";
const VOICE_FINISH: &str = "/voice/finish";
const VOICE_STOP: &str = "/voice/stop?wait=true&to=android";
/// The recording's own cap plus the transcription.
const VOICE_STOP_WAIT: Duration = Duration::from_secs(60);

/// The text of `/voice/stop`'s answer; empty when there is none.
pub fn spoken_text(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("text").and_then(|t| t.as_str()).map(|t| t.trim().to_string()))
        .unwrap_or_default()
}

/// Clears the Android capture flag however the capture ends.
struct CaptureGuard;

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        android::end_capture();
    }
}

/// Record, wait for the utterance to end, and type it into the Android app.
fn android_voice(backend: String) {
    let _guard = CaptureGuard;
    match backend_http::post(&backend, VOICE_START, "") {
        Ok(code) if (200..300).contains(&code) => {}
        Ok(code) => return eprintln!("POST {VOICE_START}: backend answered {code}"),
        Err(e) => return eprintln!("POST {VOICE_START}: {e}"),
    }
    match backend_http::post_for_body(&backend, VOICE_STOP, "", VOICE_STOP_WAIT) {
        Ok((200, body)) => android::type_text(&spoken_text(&body)),
        Ok((code, _)) => eprintln!("POST {VOICE_STOP}: backend answered {code}"),
        Err(e) => eprintln!("POST {VOICE_STOP}: {e}"),
    }
}

/// The remote's keys read past the webview, and the TV and sleep they drive.
#[cfg(target_os = "linux")]
struct Remote {
    app: tauri::AppHandle,
    backend: String,
    last_volume: Mutex<Option<Instant>>,
    tv: Mutex<TvWake>,
    power: Mutex<PowerButton>,
}

#[cfg(target_os = "linux")]
impl Remote {
    /// Change what the box knows about the TV. The remote is held or given
    /// back in the same breath, so the two cannot disagree.
    fn with_tv<R>(&self, change: impl FnOnce(&mut TvWake) -> R) -> R {
        let mut tv = self.tv.lock().unwrap();
        let result = change(&mut tv);
        input::remote::hold_keys(tv.holds_keys());
        result
    }

    fn on_events(self: &Arc<Self>, events: &[RemoteEvent]) {
        // The box may have woken a moment ago without the watcher noticing yet.
        resume::notice();
        // Before the press below changes it: this key found the TV off, or on its way.
        let found = self.tv.lock().unwrap().clone();
        let power = events.contains(&RemoteEvent::Key(RemoteKey::Power));
        for event in events {
            match *event {
                // Power decides about the TV itself, when it knows what the press is.
                RemoteEvent::Person if !power => self.person(),
                RemoteEvent::Person => {}
                RemoteEvent::Key(key) if key_acts(&found, key) => self.on_key(key),
                RemoteEvent::Key(_) => {}
                RemoteEvent::PowerReleased => {
                    let press = self.power.lock().unwrap().release(Instant::now());
                    self.on_power(press);
                }
            }
        }
    }

    /// A person pressed something: bring the TV on if the box thinks it is
    /// off and the TV does not say it is on. Off the reader's thread, so no
    /// key waits on the TV.
    fn person(self: &Arc<Self>) {
        if !self.with_tv(|tv| tv.person(Instant::now())) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            if tv_state(&me.backend).needs_on() {
                me.ask_tv_on();
            } else {
                me.with_tv(|tv| tv.answered(TvAnswer::On, Instant::now()));
            }
        });
    }

    /// Ask for the TV, on the calling thread; the box must already be asking.
    fn ask_tv_on(&self) {
        let asked = Instant::now();
        let answer = tv_answer(backend_http::post(&self.backend, TV_ON, ""));
        if answer == TvAnswer::On {
            // Keep holding the keys until there is a picture to steer by. The
            // TV says "on" long before it shows one, so give it its time too.
            wait_for_tv_on(|| tv_state(&self.backend), || std::thread::sleep(TV_ON_LOOK_EVERY), TV_ON_LOOKS);
            std::thread::sleep(picture_wait(asked.elapsed()));
        }
        self.with_tv(|tv| tv.answered(answer, Instant::now()));
    }

    fn on_key(self: &Arc<Self>, key: RemoteKey) {
        let app = &self.app;
        match key {
            RemoteKey::Home => windows::go_home(app),
            RemoteKey::RightClick => {
                if android::is_open() {
                    windows::go_home(app);
                }
            }
            RemoteKey::Voice => match voice_route(windows::main_in_front(app), android::is_open()) {
                VoiceRoute::Web => {
                    if let Some(window) = windows::main_window(app) {
                        let _ = window.eval(&js_call(&InputEvent { dir: home_player_shell_core::input::Dir::Voice, source: home_player_shell_core::input::Source::Key }));
                    }
                }
                VoiceRoute::Android => {
                    if android::begin_capture() {
                        let backend = self.backend.clone();
                        std::thread::spawn(move || android_voice(backend));
                    } else {
                        backend_http::post_in_background(self.backend.clone(), VOICE_FINISH, String::new());
                    }
                }
                VoiceRoute::Ignore => {}
            },
            RemoteKey::Power => {
                // The press that woke the box must not put it back to sleep
                // or open the menu; it only brings the TV on.
                if resume::resumed_within(WAKE_GRACE) {
                    self.person();
                    return;
                }
                let id = self.power.lock().unwrap().press(Instant::now());
                let me = self.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(LONG_PRESS);
                    let press = me.power.lock().unwrap().held(id, Instant::now());
                    me.on_power(press);
                });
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
                let mut last = self.last_volume.lock().unwrap();
                if last.is_some_and(|at| at.elapsed() < VOLUME_EVERY) && key != RemoteKey::Mute {
                    return;
                }
                *last = Some(Instant::now());
                let step = volume_step(key).unwrap_or("up");
                backend_http::post_in_background(
                    self.backend.clone(),
                    "/home-assistant/receiver/volume",
                    format!(r#"{{"step":"{step}"}}"#),
                );
                // The receiver has no screen of its own here: show where it went.
                windows::flash_volume(&self.app);
            }
        }
    }

    fn on_power(self: &Arc<Self>, press: Option<PowerPress>) {
        match press {
            Some(PowerPress::Long) => {
                windows::show_overlay(&self.app, windows::OverlayMode::Power);
                // A menu on a dark TV is no use to anyone.
                self.person();
            }
            Some(PowerPress::Short) => {
                let me = self.clone();
                std::thread::spawn(move || {
                    // The Godnatt prompt is up, so the TV was on a moment ago: the
                    // TV-state read is skipped. Should it have gone to standby
                    // meanwhile, this tap sleeps the box (as it did before any
                    // prompt) rather than waking the TV; a person tapping Power
                    // at a prompt asking about sleep means sleep.
                    if windows::goodnight_open(&me.app) {
                        return me.on_sleep_tap(true);
                    }
                    match tap_action(tv_state(&me.backend)) {
                        Tap::WakeTv => {
                            me.with_tv(|tv| tv.ask());
                            me.ask_tv_on();
                        }
                        Tap::Sleep => me.on_sleep_tap(false),
                    }
                });
            }
            None => {}
        }
    }

    /// A tap that would sleep the box: in the evening window it first asks
    /// "Godnatt?", and a second tap while that is up chooses the focused button.
    ///
    /// A tap must always do something: with no overlay page to ask in, the
    /// box sleeps; and a second tap the page did not take (no prompt there:
    /// not loaded, panicked, reloading) sleeps it too, as Power always has.
    fn on_sleep_tap(&self, goodnight_open: bool) {
        let in_window = if goodnight_open { None } else { evening_in_window(&self.backend) };
        // Only worth asking the page when there is something to show.
        let overlay_ready = in_window == Some(true) && windows::overlay_page_ready(&self.app);
        match sleep_tap(in_window, goodnight_open, overlay_ready) {
            SleepTap::AskGoodnight => windows::show_overlay(&self.app, windows::OverlayMode::Goodnight),
            SleepTap::Choose => {
                let answer = windows::choose_in_overlay(&self.app);
                if choose_falls_through(answer.as_deref()) {
                    eprintln!("power: no Godnatt prompt took the tap ({answer:?}); sleeping");
                    self.sleep();
                }
            }
            SleepTap::Sleep => self.sleep(),
        }
    }

    /// The TV off, then the box to sleep: what the power menu's Sleep does.
    /// Blocks for the TV's answer, so call it off the reader's thread.
    fn sleep(&self) {
        windows::hide_overlay(&self.app);
        self.with_tv(|tv| tv.went_dark());
        match backend_http::post_within(&self.backend, TV_OFF, "", TV_OFF_WAIT) {
            Ok(code) if (200..300).contains(&code) => {}
            Ok(code) => eprintln!("POST {TV_OFF}: backend answered {code}"),
            Err(e) => eprintln!("POST {TV_OFF}: {e}"),
        }
        if let Err(e) = power::run(power::PowerAction::Suspend) {
            eprintln!("{e}");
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
            commands::bridge_bring_front,
            commands::bridge_open_store,
            commands::bridge_gamepads,
            commands::bridge_watch_pads,
            commands::bridge_power,
            commands::bridge_hold_front,
            commands::bridge_reveal,
            commands::bridge_stop_stream,
            commands::bridge_end_stream,
            commands::bridge_set_refresh,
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
            let overlay = windows::build_overlay(app, &bridge::inject::bridge_init_script())?;
            #[cfg(target_os = "linux")]
            if let Some(main) = app.get_webview_window("main") {
                webkit_features::apply(&main);
                webkit_features::apply(&overlay);
            }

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
            input::gamepad::spawn_gamepad_reader(sink.clone(), Arc::new(PadWebSink { app: handle.clone() }));
            input::cec::spawn_cec_reader(sink);

            // A remote's Home, Menu, Power and volume keys, which must work
            // whatever is in front, and any key a person presses, which
            // brings the TV on if the box woke without one.
            #[cfg(target_os = "linux")]
            {
                let remote = Arc::new(Remote {
                    app: handle.clone(),
                    backend: backend.clone(),
                    last_volume: Mutex::new(None),
                    tv: Mutex::new(TvWake::new()),
                    power: Mutex::new(PowerButton::new()),
                });
                // The TV starts out presumed off, so the keys start out held,
                // unless it says otherwise (the shell restarted under a film).
                remote.with_tv(|_| ());
                let started = remote.clone();
                std::thread::spawn(move || {
                    if tv_state(&started.backend) == TvState::On {
                        started.with_tv(|tv| {
                            tv.ask();
                            tv.answered(TvAnswer::On, Instant::now());
                        });
                    }
                });
                // Whatever woke the box, the TV went off with it. It stays off
                // unless the remote did the waking, or until a person presses
                // something (core::tv).
                let woke = remote.clone();
                // A crash or kill mid-film must not leave the TV off 60 Hz.
                std::thread::spawn(|| refresh::set(None, false));
                resume::watch(move || {
                    std::thread::spawn(refresh::restore_unless_film);
                    woke.with_tv(|tv| tv.went_dark());
                    let me = woke.clone();
                    std::thread::spawn(move || {
                        let marker = std::path::Path::new(resume::REMOTE_WOKE_FILE);
                        if resume::remote_woke_box(marker, resume::REMOTE_WOKE_WAIT) {
                            me.person();
                        }
                    });
                });
                input::remote::spawn_remote_reader(Arc::new(move |events: &[RemoteEvent]| {
                    remote.on_events(events)
                }));
            }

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

    #[test]
    fn voice_route_by_what_is_in_front() {
        assert_eq!(voice_route(true, false), VoiceRoute::Web);
        // The kiosk in front wins, even with an Android app marked open.
        assert_eq!(voice_route(true, true), VoiceRoute::Web);
        assert_eq!(voice_route(false, true), VoiceRoute::Android);
        assert_eq!(voice_route(false, false), VoiceRoute::Ignore);
    }

    #[test]
    fn the_text_of_a_voice_answer() {
        assert_eq!(spoken_text(r#"{"text":"Sök efter Bamse"}"#), "Sök efter Bamse");
        assert_eq!(spoken_text(r#"{"text":"  "}"#), "");
        assert_eq!(spoken_text("garbage"), "");
    }

    #[test]
    fn the_backends_answer_to_tv_on() {
        assert_eq!(tv_answer(Ok(200)), TvAnswer::On);
        assert_eq!(tv_answer(Ok(404)), TvAnswer::NoTv);
        assert_eq!(tv_answer(Ok(502)), TvAnswer::Failed);
        assert_eq!(tv_answer(Err("refused".into())), TvAnswer::Failed);
    }
}
