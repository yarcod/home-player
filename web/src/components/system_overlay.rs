//! The overlay window's page: the power menu, and the menu that comes up over
//! a game. It runs in its own window, over whatever is in front, so it is a
//! separate root rather than part of `App`.

use crate::api;
use crate::bridge;
use crate::config::backend_base_url;
use crate::dom_nav;
use crate::input;
use crate::nav::Direction;
use leptos::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

pub const SYSTEM_SCOPE: &str = ".system-overlay";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMode {
    Power,
    Game,
    /// "Louder than the safe limit?", brought up by the volume bar.
    Limit,
}

impl OverlayMode {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "power" => Some(OverlayMode::Power),
            "game" => Some(OverlayMode::Game),
            "limit" => Some(OverlayMode::Limit),
            _ => None,
        }
    }
}

/// Whether this page is the overlay window's rather than the homescreen's.
/// The shell says so before the page runs; `#overlay` does it in a browser.
pub fn is_overlay_view() -> bool {
    let Some(win) = web_sys::window() else { return false };
    let flagged = js_sys::Reflect::get(&win, &"__HOMEPLAYER_VIEW__".into())
        .ok()
        .and_then(|v| v.as_string())
        .is_some_and(|v| v == "overlay");
    flagged || win.location().hash().is_ok_and(|h| h.starts_with("#overlay"))
}

/// What a press does in the overlay. Anything not here is ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayInput {
    Step,
    Activate,
    Close,
    Home,
}

pub fn overlay_input(dir: Direction) -> Option<OverlayInput> {
    match dir {
        Direction::Up | Direction::Down | Direction::Left | Direction::Right => Some(OverlayInput::Step),
        Direction::Select => Some(OverlayInput::Activate),
        Direction::Back | Direction::Menu => Some(OverlayInput::Close),
        Direction::Home => Some(OverlayInput::Home),
        Direction::Info | Direction::PlayPause => None,
    }
}

fn close() {
    spawn_local(async {
        if let Err(e) = bridge::hide_overlay().await {
            leptos::logging::error!("hide overlay: {e}");
        }
    });
}

/// Out of the game to the homescreen. Moonlight is ended the way any stream
/// ends, so the homescreen and the backend do what they always do then: the
/// claim counts down its grace period, and the game left running on the PC
/// resumes if it is started again.
async fn end_stream_and_go_home() {
    bridge::end_stream().await;
    if let Err(e) = bridge::go_home().await {
        leptos::logging::error!("go home: {e}");
    }
}

/// Read what is streamed, for Quit game to name it and offer its library.
/// Until it answers (or if it can't), the game is unnamed and only home is
/// offered.
fn read_streamed(base: String, streamed: RwSignal<api::Streamed>) {
    streamed.set(api::Streamed::default());
    spawn_local(async move {
        match api::fetch_streamed(&base).await {
            Ok(found) => streamed.set(found),
            Err(e) => leptos::logging::warn!("what is streamed: {e}"),
        }
    });
}

/// Out of the quit dialog, back to the menu with Quit game in focus.
fn back_to_menu(confirm_quit: RwSignal<bool>) {
    confirm_quit.set(false);
    dom_nav::after_render(|| dom_nav::enter_at(SYSTEM_SCOPE, "[data-nav=quit]"));
}

#[component]
pub fn SystemOverlay() -> impl IntoView {
    let mode = create_rw_signal(None::<OverlayMode>);
    let busy = create_rw_signal(None::<&'static str>);
    // Quit game asks where to go before anything is quit.
    let confirm_quit = create_rw_signal(false);
    let streamed = create_rw_signal(api::Streamed::default());
    let base = backend_base_url();
    let base_for_limit = base.clone();

    // window.__HOMEPLAYER_OVERLAY__(mode), called by the shell as it shows the window.
    {
        let base = base.clone();
        let open = Closure::<dyn Fn(JsValue)>::new(move |m: JsValue| {
            let next = m.as_string().as_deref().and_then(OverlayMode::from_str);
            busy.set(None);
            confirm_quit.set(false);
            if next == Some(OverlayMode::Game) {
                read_streamed(base.clone(), streamed);
            }
            mode.set(next);
            dom_nav::after_render(|| dom_nav::enter_at(SYSTEM_SCOPE, "[data-primary]"));
        });
        if let Some(win) = web_sys::window() {
            let _ = js_sys::Reflect::set(&win, &"__HOMEPLAYER_OVERLAY__".into(), open.as_ref());
        }
        open.forget();
    }
    // In a browser, #overlay=power shows it without a shell.
    if let Some(m) = web_sys::window()
        .and_then(|w| w.location().hash().ok())
        .and_then(|h| h.strip_prefix("#overlay=").and_then(OverlayMode::from_str))
    {
        if m == OverlayMode::Game {
            read_streamed(base.clone(), streamed);
        }
        mode.set(Some(m));
        dom_nav::after_render(|| dom_nav::enter_at(SYSTEM_SCOPE, "[data-primary]"));
    }

    input::register_input(move |dir| match overlay_input(dir) {
        Some(OverlayInput::Step) => dom_nav::step(SYSTEM_SCOPE, dir),
        Some(OverlayInput::Activate) => {
            dom_nav::activate(SYSTEM_SCOPE);
        }
        // Back out of the quit dialog is back to the menu, as its Cancel.
        Some(OverlayInput::Close) if confirm_quit.get_untracked() => back_to_menu(confirm_quit),
        Some(OverlayInput::Close) => close(),
        Some(OverlayInput::Home) => spawn_local(async {
            let _ = bridge::go_home().await;
        }),
        None => {}
    });

    // Sleep and shut down take the TV with them; a TV Home Assistant can't
    // reach is no reason not to sleep, so its answer is not waited on for long.
    let power = {
        let base = base.clone();
        move |action: &'static str, label: &'static str, tv_off: bool| {
            let base = base.clone();
            busy.set(Some(label));
            spawn_local(async move {
                if tv_off {
                    if let Err(e) = api::tv_power(&base, "off").await {
                        leptos::logging::warn!("tv off: {e}");
                    }
                }
                if let Err(e) = bridge::power(action).await {
                    leptos::logging::error!("{action}: {e}");
                    busy.set(None);
                }
            });
        }
    };
    // Quit what runs on the PC first: ending the stream alone would leave it
    // there to resume. Out is what was asked for, so home even if it won't quit
    // (the next launch then offers to quit it). To its library (`store`), only
    // once it has quit: the library's stream would find the game in its way.
    let quit = {
        let base = base.clone();
        move |store: Option<String>| {
            let base = base.clone();
            busy.set(Some("Quitting the game…"));
            spawn_local(async move {
                let closed = api::close_game_app(&base).await;
                if let Err(e) = &closed {
                    leptos::logging::warn!("quit game: {e}");
                }
                match store {
                    Some(source) if closed.is_ok() => bridge::open_store(&source).await,
                    _ => end_stream_and_go_home().await,
                }
            });
        }
    };
    let volume = move |step: &'static str| {
        let base = base.clone();
        spawn_local(async move {
            if let Err(e) = api::receiver_volume(&base, step).await {
                leptos::logging::warn!("volume: {e}");
            }
        });
    };

    view! {
        <div class="system-overlay" data-testid="system-overlay" class:shown=move || mode.get().is_some()>
            {move || match (mode.get(), busy.get()) {
                (_, Some(label)) => view! { <p class="system-busy">{label}</p> }.into_view(),
                (Some(OverlayMode::Game), None) if confirm_quit.get() => {
                    let to_home = quit.clone();
                    let to_library = quit.clone();
                    let playing = streamed.get();
                    let question = match &playing.title {
                        Some(title) => format!("Quit {title}?"),
                        None => "Quit the game?".to_string(),
                    };
                    view! {
                        <div class="system-panel quit-confirm" data-testid="quit-confirm">
                            <p class="quit-confirm-title">{question}</p>
                            <div class="system-small">
                                {playing.store.map(|store| view! {
                                    <button class="hero-btn" data-nav="library" data-testid="quit-library"
                                            on:click=move |_| to_library(Some(store.source.clone()))>
                                        {format!("Quit to {}", store.title)}
                                    </button>
                                })}
                                <button class="hero-btn primary" data-nav="home" data-primary data-testid="quit-home"
                                        on:click=move |_| to_home(None)>"Quit to Home Player"</button>
                                <button class="hero-btn" data-nav="cancel" data-testid="quit-cancel"
                                        on:click=move |_| back_to_menu(confirm_quit)>"Cancel"</button>
                            </div>
                        </div>
                    }.into_view()
                }
                (Some(OverlayMode::Power), None) => {
                    let power = power.clone();
                    let sleep = power.clone();
                    let off = power.clone();
                    view! {
                        <div class="system-panel power-menu" data-testid="power-menu">
                            <button class="system-sleep" data-nav="sleep" data-primary data-testid="power-sleep"
                                    on:click=move |_| sleep("suspend", "Going to sleep…", true)>
                                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M12.3 3a9 9 0 1 0 8.7 11.4A7.5 7.5 0 0 1 12.3 3z"/></svg>
                                "Sleep"
                            </button>
                            <div class="system-small">
                                <button class="hero-btn" data-nav="reboot" data-testid="power-reboot"
                                        on:click=move |_| power("reboot", "Restarting…", false)>"Restart"</button>
                                <button class="hero-btn" data-nav="poweroff" data-testid="power-off"
                                        on:click=move |_| off("poweroff", "Shutting down…", true)>"Shut down"</button>
                                <button class="hero-btn" data-nav="cancel" data-testid="power-cancel"
                                        on:click=move |_| close()>"Cancel"</button>
                            </div>
                        </div>
                    }.into_view()
                }
                (Some(OverlayMode::Game), None) => {
                    let down = volume.clone();
                    let up = volume.clone();
                    view! {
                        <div class="system-panel game-menu" data-testid="game-menu">
                            <button class="hero-btn primary" data-nav="resume" data-primary data-testid="game-resume"
                                    on:click=move |_| close()>"Back to game"</button>
                            <button class="hero-btn" data-nav="home" data-testid="game-home"
                                    on:click=move |_| spawn_local(end_stream_and_go_home())>
                                "Home Player"
                            </button>
                            <div class="system-small">
                                <button class="hero-btn" data-nav="quit" data-testid="game-quit"
                                        on:click=move |_| {
                                            confirm_quit.set(true);
                                            dom_nav::after_render(|| dom_nav::enter_at(SYSTEM_SCOPE, "[data-primary]"));
                                        }>"Quit game"</button>
                                <button class="hero-btn" data-nav="vol-down" data-testid="game-volume-down"
                                        on:click=move |_| down("down")>"Volume −"</button>
                                <button class="hero-btn" data-nav="vol-up" data-testid="game-volume-up"
                                        on:click=move |_| up("up")>"Volume +"</button>
                                <button class="hero-btn" data-nav="power" data-testid="game-power"
                                        on:click=move |_| {
                                            mode.set(Some(OverlayMode::Power));
                                            dom_nav::after_render(|| dom_nav::enter_at(SYSTEM_SCOPE, "[data-primary]"));
                                        }>"Power…"</button>
                            </div>
                        </div>
                    }.into_view()
                }
                (Some(OverlayMode::Limit), None) => {
                    let base = base_for_limit.clone();
                    view! {
                        <div class="system-panel volume-limit" data-testid="volume-limit">
                            <p class="volume-limit-title">"Louder than the safe volume?"</p>
                            <p class="volume-limit-detail">
                                "The receiver is at its safe limit. Going past it can hurt ears and speakers."
                            </p>
                            <div class="system-small">
                                <button class="hero-btn primary" data-nav="keep" data-primary data-testid="volume-limit-keep"
                                        on:click=move |_| close()>"Keep it here"</button>
                                <button class="hero-btn" data-nav="louder" data-testid="volume-limit-louder"
                                        on:click=move |_| {
                                            let base = base.clone();
                                            spawn_local(async move {
                                                if let Err(e) = api::receiver_volume_unlock(&base).await {
                                                    leptos::logging::warn!("volume unlock: {e}");
                                                }
                                            });
                                            close();
                                        }>"Yes, louder"</button>
                            </div>
                        </div>
                    }.into_view()
                }
                (None, None) => ().into_view(),
            }}
        </div>
    }
}
