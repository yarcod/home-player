//! The overlay window's page: the power menu, and the menu that comes up over
//! a game. It runs in its own window, over whatever is in front, so it is a
//! separate root rather than part of `App`.

use crate::api;
use crate::bridge;
use crate::config::backend_base_url;
use crate::dom_nav;
use crate::i18n::t;
use crate::input;
use crate::nav::Direction;
use leptos::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

pub const SYSTEM_SCOPE: &str = ".system-overlay";

/// What the overlay is doing while it waits for the system, said while it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Busy {
    Quitting,
    Sleeping,
    Restarting,
    ShuttingDown,
    /// Home Assistant did not answer Godnatt; the box sleeps anyway.
    GoodnightFailed,
}

impl Busy {
    fn text(self) -> String {
        match self {
            Busy::Quitting => t::games_busy_quitting(),
            Busy::Sleeping => t::games_busy_sleeping(),
            Busy::Restarting => t::games_busy_restarting(),
            Busy::ShuttingDown => t::games_busy_shutting_down(),
            Busy::GoodnightFailed => t::home_ha_goodnight_failed(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMode {
    Power,
    Game,
    /// "Louder than the safe limit?", brought up by the volume bar.
    Limit,
    /// "Godnatt?", brought up by a Power tap in the evening window.
    Goodnight,
}

impl OverlayMode {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "power" => Some(OverlayMode::Power),
            "game" => Some(OverlayMode::Game),
            "limit" => Some(OverlayMode::Limit),
            "goodnight" => Some(OverlayMode::Goodnight),
            _ => None,
        }
    }
}

/// How long the Godnatt prompt waits for an answer before choosing for itself.
pub const GOODNIGHT_TIMEOUT_MS: u32 = 15_000;
/// How long Godnatt waits for Home Assistant before the box sleeps anyway.
const GOODNIGHT_WAIT_MS: u32 = 5_000;
/// How long "could not reach Home Assistant" stays up before the box sleeps.
const GOODNIGHT_FAILED_SHOWN_MS: u32 = 1_500;
/// How long the evening run gets to hear that the box is going to sleep.
const EVENING_SLEEPING_WAIT_MS: u32 = 1_000;

/// What the Godnatt prompt chooses when nobody answers: the `data-nav` of
/// "Bara sov". Leaving the lights as they are is the household's default.
pub fn goodnight_timeout_choice() -> &'static str {
    "just-sleep"
}

/// Whether a Godnatt choice made when the overlay's open/close count was
/// `chosen_at` should still sleep the box now that it is `opened_now`. Back,
/// Home or a long press for the power menu during the wait for Home Assistant
/// close or reopen the overlay, and the person no longer means sleep then.
pub fn choice_still_wanted(chosen_at: u64, opened_now: u64) -> bool {
    chosen_at == opened_now
}

/// `fut`'s answer, or None if it takes longer than `ms`.
async fn within<T>(ms: u32, fut: impl std::future::Future<Output = T>) -> Option<T> {
    use futures::future::{select, Either};
    let fut = Box::pin(fut);
    let timer = gloo_timers::future::TimeoutFuture::new(ms);
    match select(fut, timer).await {
        Either::Left((answer, _)) => Some(answer),
        Either::Right(_) => None,
    }
}

/// Click the overlay's button with `data-nav` `nav`, as a person would.
fn click_nav(nav: &str) {
    let found = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector(&format!("{SYSTEM_SCOPE} [data-nav=\"{nav}\"]")).ok().flatten())
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok());
    if let Some(el) = found {
        el.click();
    }
}

/// Unanswered for GOODNIGHT_TIMEOUT_MS, the prompt chooses "Bara sov". Any key,
/// a close, or the overlay opening again bumps `asked` and so calls it off.
fn time_out_goodnight(asked: RwSignal<u64>, mode: RwSignal<Option<OverlayMode>>, busy: RwSignal<Option<Busy>>) {
    let at = asked.get_untracked();
    spawn_local(async move {
        gloo_timers::future::TimeoutFuture::new(GOODNIGHT_TIMEOUT_MS).await;
        if asked.get_untracked() == at
            && mode.get_untracked() == Some(OverlayMode::Goodnight)
            && busy.get_untracked().is_none()
        {
            click_nav(goodnight_timeout_choice());
        }
    });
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
        Direction::Info | Direction::PlayPause | Direction::Voice | Direction::VoiceEnd => None,
    }
}

fn close() {
    spawn_local(async {
        if let Err(e) = bridge::hide_overlay().await {
            leptos::logging::error!("hide overlay: {e}");
        }
    });
}

/// Out of the game, back to the homescreen as it was left: the row or library
/// the game was started from, with its filters and focus, not its start.
/// Moonlight is ended the way any stream ends, so the homescreen and the
/// backend do what they always do then: the claim counts down its grace
/// period, and the game left running on the PC resumes if it is started again.
async fn end_stream_and_come_back() {
    bridge::end_stream().await;
    bridge::bring_front().await;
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
    let busy = create_rw_signal(None::<Busy>);
    // Quit game asks where to go before anything is quit.
    let confirm_quit = create_rw_signal(false);
    let streamed = create_rw_signal(api::Streamed::default());
    // Bumped by every key, close and opening: what the Godnatt timer checks.
    let asked = create_rw_signal(0u64);
    // Bumped only when the shell opens or closes the overlay (not by keys: an
    // impatient Select during the wait must not call off a sleep that was
    // chosen). What a choice under way checks before it sleeps.
    let opened = create_rw_signal(0u64);
    let base = backend_base_url();
    let base_for_limit = base.clone();

    // window.__HOMEPLAYER_OVERLAY__(mode), called by the shell as it shows the window.
    {
        let base = base.clone();
        let open = Closure::<dyn Fn(JsValue)>::new(move |m: JsValue| {
            let next = m.as_string().as_deref().and_then(OverlayMode::from_str);
            busy.set(None);
            confirm_quit.set(false);
            asked.update(|n| *n += 1);
            opened.update(|n| *n += 1);
            if next == Some(OverlayMode::Game) {
                read_streamed(base.clone(), streamed);
            }
            mode.set(next);
            if next == Some(OverlayMode::Goodnight) {
                time_out_goodnight(asked, mode, busy);
            }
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
        if m == OverlayMode::Goodnight {
            time_out_goodnight(asked, mode, busy);
        }
        dom_nav::after_render(|| dom_nav::enter_at(SYSTEM_SCOPE, "[data-primary]"));
    }

    input::register_input(move |dir| {
        // Any key means someone is there: the Godnatt prompt no longer times out.
        asked.update(|n| *n += 1);
        match overlay_input(dir) {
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
        }
    });

    // Sleep and shut down take the TV with them; a TV Home Assistant can't
    // reach is no reason not to sleep, so its answer is not waited on for long.
    let power = {
        let base = base.clone();
        move |action: &'static str, label: Busy, tv_off: bool| {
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
            busy.set(Some(Busy::Quitting));
            spawn_local(async move {
                let closed = api::close_game_app(&base).await;
                if let Err(e) = &closed {
                    leptos::logging::warn!("quit game: {e}");
                }
                match store {
                    Some(source) if closed.is_ok() => bridge::open_store(&source).await,
                    _ => end_stream_and_come_back().await,
                }
            });
        }
    };
    // Godnatt prompt: with `ask_ha`, run Godnatt (up to GOODNIGHT_WAIT_MS; if
    // Home Assistant does not answer, say so a moment). Either way the evening
    // run ends where it stands, then the box sleeps as the power menu's Sleep.
    let goodnight = {
        let base = base.clone();
        let power = power.clone();
        move |ask_ha: bool| {
            let base = base.clone();
            let power = power.clone();
            asked.update(|n| *n += 1);
            let chosen_at = opened.get_untracked();
            busy.set(Some(Busy::Sleeping));
            spawn_local(async move {
                if ask_ha {
                    let failed = match within(GOODNIGHT_WAIT_MS, api::goodnight(&base)).await {
                        Some(Ok(())) => false,
                        Some(Err(e)) => {
                            leptos::logging::warn!("goodnight: {e}");
                            true
                        }
                        None => {
                            leptos::logging::warn!("goodnight: no answer in {GOODNIGHT_WAIT_MS} ms");
                            true
                        }
                    };
                    if failed {
                        busy.set(Some(Busy::GoodnightFailed));
                        gloo_timers::future::TimeoutFuture::new(GOODNIGHT_FAILED_SHOWN_MS).await;
                    }
                }
                // Best effort: an evening run must not restore the lights later.
                if let Some(Err(e)) = within(EVENING_SLEEPING_WAIT_MS, api::evening_sleeping(&base)).await {
                    leptos::logging::warn!("evening sleeping: {e}");
                }
                if !choice_still_wanted(chosen_at, opened.get_untracked()) {
                    leptos::logging::log!("goodnight: the overlay closed meanwhile; not sleeping");
                    return;
                }
                power("suspend", Busy::Sleeping, true);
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
                (_, Some(label)) => view! { <p class="system-busy">{move || label.text()}</p> }.into_view(),
                (Some(OverlayMode::Game), None) if confirm_quit.get() => {
                    let to_home = quit.clone();
                    let to_library = quit.clone();
                    let playing = streamed.get();
                    let title = playing.title.clone();
                    let question = move || match &title {
                        Some(title) => t::games_quit_title(title.clone()),
                        None => t::games_quit_title_plain(),
                    };
                    view! {
                        <div class="system-panel quit-confirm" data-testid="quit-confirm">
                            <p class="quit-confirm-title">{question}</p>
                            <div class="system-small">
                                {playing.store.map(|store| {
                                    let name = store.title.clone();
                                    view! {
                                    <button class="hero-btn" data-nav="library" data-testid="quit-library"
                                            on:click=move |_| to_library(Some(store.source.clone()))>
                                        {move || t::games_quit_to_store(name.clone())}
                                    </button>
                                }})}
                                <button class="hero-btn primary" data-nav="home" data-primary data-testid="quit-home"
                                        on:click=move |_| to_home(None)>{move || t::games_quit_to_home()}</button>
                                <button class="hero-btn" data-nav="cancel" data-testid="quit-cancel"
                                        on:click=move |_| back_to_menu(confirm_quit)>{move || t::common_cancel()}</button>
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
                                    on:click=move |_| sleep("suspend", Busy::Sleeping, true)>
                                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M12.3 3a9 9 0 1 0 8.7 11.4A7.5 7.5 0 0 1 12.3 3z"/></svg>
                                {move || t::games_power_sleep()}
                            </button>
                            <div class="system-small">
                                <button class="hero-btn" data-nav="reboot" data-testid="power-reboot"
                                        on:click=move |_| power("reboot", Busy::Restarting, false)>{move || t::games_power_restart()}</button>
                                <button class="hero-btn" data-nav="poweroff" data-testid="power-off"
                                        on:click=move |_| off("poweroff", Busy::ShuttingDown, true)>{move || t::games_power_shut_down()}</button>
                                <button class="hero-btn" data-nav="cancel" data-testid="power-cancel"
                                        on:click=move |_| close()>{move || t::common_cancel()}</button>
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
                                    on:click=move |_| close()>{move || t::games_menu_back_to_game()}</button>
                            <button class="hero-btn" data-nav="home" data-testid="game-home"
                                    on:click=move |_| spawn_local(end_stream_and_come_back())>
                                {move || t::games_menu_home()}
                            </button>
                            <div class="system-small">
                                <button class="hero-btn" data-nav="quit" data-testid="game-quit"
                                        on:click=move |_| {
                                            confirm_quit.set(true);
                                            dom_nav::after_render(|| dom_nav::enter_at(SYSTEM_SCOPE, "[data-primary]"));
                                        }>{move || t::games_menu_quit()}</button>
                                <button class="hero-btn" data-nav="vol-down" data-testid="game-volume-down"
                                        on:click=move |_| down("down")>{move || t::games_menu_volume_down()}</button>
                                <button class="hero-btn" data-nav="vol-up" data-testid="game-volume-up"
                                        on:click=move |_| up("up")>{move || t::games_menu_volume_up()}</button>
                                <button class="hero-btn" data-nav="power" data-testid="game-power"
                                        on:click=move |_| {
                                            mode.set(Some(OverlayMode::Power));
                                            dom_nav::after_render(|| dom_nav::enter_at(SYSTEM_SCOPE, "[data-primary]"));
                                        }>{move || t::games_menu_power()}</button>
                            </div>
                        </div>
                    }.into_view()
                }
                (Some(OverlayMode::Goodnight), None) => {
                    let and_sleep = goodnight.clone();
                    let just_sleep = goodnight.clone();
                    view! {
                        <div class="system-panel goodnight" data-testid="goodnight">
                            <p class="goodnight-title">{move || t::home_ha_goodnight_ask()}</p>
                            <div class="system-small">
                                <button class="hero-btn primary" data-nav="goodnight" data-primary data-testid="goodnight-and-sleep"
                                        on:click=move |_| and_sleep(true)>
                                    <svg viewBox="0 0 24 24" fill="currentColor"><path d="M12.3 3a9 9 0 1 0 8.7 11.4A7.5 7.5 0 0 1 12.3 3z"/></svg>
                                    {move || t::home_ha_goodnight_and_sleep()}
                                </button>
                                <button class="hero-btn" data-nav="just-sleep" data-testid="goodnight-just-sleep"
                                        on:click=move |_| just_sleep(false)>{move || t::home_ha_just_sleep()}</button>
                            </div>
                        </div>
                    }.into_view()
                }
                (Some(OverlayMode::Limit), None) => {
                    let base = base_for_limit.clone();
                    view! {
                        <div class="system-panel volume-limit" data-testid="volume-limit">
                            <p class="volume-limit-title">{move || t::games_volume_limit_title()}</p>
                            <p class="volume-limit-detail">
                                {move || t::games_volume_limit_detail()}
                            </p>
                            <div class="system-small">
                                <button class="hero-btn primary" data-nav="keep" data-primary data-testid="volume-limit-keep"
                                        on:click=move |_| close()>{move || t::games_volume_limit_keep()}</button>
                                <button class="hero-btn" data-nav="louder" data-testid="volume-limit-louder"
                                        on:click=move |_| {
                                            let base = base.clone();
                                            spawn_local(async move {
                                                if let Err(e) = api::receiver_volume_unlock(&base).await {
                                                    leptos::logging::warn!("volume unlock: {e}");
                                                }
                                            });
                                            close();
                                        }>{move || t::games_volume_limit_louder()}</button>
                            </div>
                        </div>
                    }.into_view()
                }
                (None, None) => ().into_view(),
            }}
        </div>
    }
}
