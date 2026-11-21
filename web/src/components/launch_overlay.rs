use crate::components::pc_pill::{clock, now_s};
use crate::i18n::t;
use crate::launch_flow::{blur_for_phase, launch_target, step_label, step_states, waking_left, waking_since, STEPS};
use crate::model::LaunchSession;
use crate::pads::{Pads, Shown};
use leptos::*;

/// A step's picture, drawn in the label's colour.
fn step_icon(step: &str) -> View {
    let path = match step {
        // A graphics card: its board and fan.
        "gpu" => "M3 7h18v10H3zM6 17v2M10 17v2M9 12m-2.5 0a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0M15 10h3M15 14h3",
        // The gaming PC: a screen on its stand.
        "pc" => "M3 4h18v12H3zM8 20h8M12 16v4",
        // The stream: waves reaching the TV.
        "stream" => "M4.5 10.5a10.5 10.5 0 0 1 15 0M7.8 13.8a6 6 0 0 1 8.4 0M12 17.5v.01",
        // The game: a gamepad.
        _ => "M7 8h10a4 4 0 0 1 3.9 4.8l-.9 4a2.4 2.4 0 0 1-4.2 1L14 16h-4l-1.8 1.8a2.4 2.4 0 0 1-4.2-1l-.9-4A4 4 0 0 1 7 8zM8 11v3M6.5 12.5h3M15.5 12h.01M17.5 13.5h.01",
    };
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"
             stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d=path />
        </svg>
    }
    .into_view()
}

/// The steps from pressing Play to the game, ticking off as they pass. The
/// one under way breathes; one skipped (the PC already awake) is done at once.
fn track_view(phase: Memo<String>) -> View {
    let state = move |i: usize| step_states(&phase.get()).map(|s| s[i].as_str()).unwrap_or("pending");
    view! {
        <ol class="launch-track" data-testid="launch-track">
            {STEPS.iter().enumerate().map(|(i, step)| view! {
                <li class="launch-track-step" data-step=*step data-state=move || state(i)>
                    <span class="launch-track-icon">{step_icon(step)}</span>
                    <span class="launch-track-label">{move || step_label(step)}</span>
                </li>
            }).collect_view()}
        </ol>
    }
    .into_view()
}

/// Waking's countdown under the track, and beside the spotlight the way out
/// that keeps the PC waking.
fn waking_view(spotlight: bool) -> View {
    let now = clock();
    let left = move || {
        now.track();
        waking_left(now_s(), waking_since())
    };
    view! {
        <p class="launch-eta" data-testid="launch-eta">{move || t::games_waking_left(left() as i64)}</p>
        {spotlight.then(|| view! {
            <p class="launch-hint" data-testid="launch-hint">{move || t::games_spotlight_hint()}</p>
        })}
    }
    .into_view()
}

/// One control drawn on a device: lit while it is held.
fn lit(held: &Memo<Vec<String>>, name: &'static str) -> impl Fn() -> &'static str + Copy {
    let held = *held;
    move || if held.with(|h| h.iter().any(|c| c == name)) { "true" } else { "false" }
}

/// The face buttons' letters, by where they are, for the pad's maker.
fn face_labels(kind: &str) -> [&'static str; 4] {
    // north, west, east, south
    match kind {
        "xbox" => ["Y", "X", "B", "A"],
        "nintendo" => ["X", "Y", "A", "B"],
        "playstation" => ["△", "□", "○", "✕"],
        _ => ["", "", "", ""],
    }
}

/// A pad, drawn from above: shoulders and triggers, the D-pad, the face
/// buttons, the sticks (which move), and select, start and home.
fn pad_picture(kind: String, held: Memo<Vec<String>>, sticks: Memo<[(f64, f64); 2]>) -> View {
    let [n, w, e, s] = face_labels(&kind);
    let stick = move |i: usize| {
        move || sticks.with(|s| format!("translate({:.1}px, {:.1}px)", s[i].0 * 4.0, s[i].1 * 4.0))
    };
    view! {
        <svg class="device-picture" viewBox="0 0 120 84" aria-hidden="true">
            <rect class="device-control" data-control="l2" data-held=lit(&held, "l2") x="16" y="2" width="22" height="6" rx="3" />
            <rect class="device-control" data-control="r2" data-held=lit(&held, "r2") x="82" y="2" width="22" height="6" rx="3" />
            <rect class="device-control" data-control="l1" data-held=lit(&held, "l1") x="12" y="11" width="30" height="6" rx="3" />
            <rect class="device-control" data-control="r1" data-held=lit(&held, "r1") x="78" y="11" width="30" height="6" rx="3" />
            <path class="device-body" d="M22 20h76c12 0 18 10 20 26l2 18c1 10-8 17-16 12l-14-10H30L16 76c-8 5-17-2-16-12l2-18c2-16 8-26 20-26z" />
            <rect class="device-control" data-control="up" data-held=lit(&held, "up") x="25" y="27" width="8" height="9" rx="1.5" />
            <rect class="device-control" data-control="down" data-held=lit(&held, "down") x="25" y="44" width="8" height="9" rx="1.5" />
            <rect class="device-control" data-control="left" data-held=lit(&held, "left") x="16" y="36" width="9" height="8" rx="1.5" />
            <rect class="device-control" data-control="right" data-held=lit(&held, "right") x="33" y="36" width="9" height="8" rx="1.5" />
            <g class="device-face">
                <circle class="device-control" data-control="north" data-held=lit(&held, "north") cx="90" cy="28" r="5.5" />
                <circle class="device-control" data-control="west" data-held=lit(&held, "west") cx="80" cy="38" r="5.5" />
                <circle class="device-control" data-control="east" data-held=lit(&held, "east") cx="100" cy="38" r="5.5" />
                <circle class="device-control" data-control="south" data-held=lit(&held, "south") cx="90" cy="48" r="5.5" />
                <text x="90" y="28">{n}</text>
                <text x="80" y="38">{w}</text>
                <text x="100" y="38">{e}</text>
                <text x="90" y="48">{s}</text>
            </g>
            <rect class="device-control" data-control="select" data-held=lit(&held, "select") x="48" y="30" width="8" height="4" rx="2" />
            <rect class="device-control" data-control="start" data-held=lit(&held, "start") x="64" y="30" width="8" height="4" rx="2" />
            <circle class="device-control" data-control="home" data-held=lit(&held, "home") cx="60" cy="42" r="3.5" />
            <circle class="device-well" cx="44" cy="60" r="8" />
            <circle class="device-well" cx="76" cy="60" r="8" />
            <circle class="device-control device-stick" data-control="l3" data-held=lit(&held, "l3") cx="44" cy="60" r="5.5" style:transform=stick(0) />
            <circle class="device-control device-stick" data-control="r3" data-held=lit(&held, "r3") cx="76" cy="60" r="5.5" style:transform=stick(1) />
        </svg>
    }
    .into_view()
}

/// A keyboard, by its regions: not every keyboard says which keys it has, so
/// the part of it pressed is what lights.
fn keyboard_picture(held: Memo<Vec<String>>) -> View {
    view! {
        <svg class="device-picture" viewBox="0 0 164 62" aria-hidden="true">
            <rect class="device-body" x="1" y="1" width="162" height="60" rx="5" />
            <rect class="device-control" data-control="function" data-held=lit(&held, "function") x="6" y="5" width="118" height="7" rx="2" />
            <rect class="device-control" data-control="numbers" data-held=lit(&held, "numbers") x="6" y="15" width="118" height="8" rx="2" />
            <rect class="device-control" data-control="modifiers" data-held=lit(&held, "modifiers") x="6" y="26" width="14" height="30" rx="2" />
            <rect class="device-control" data-control="letters" data-held=lit(&held, "letters") x="23" y="26" width="82" height="19" rx="2" />
            <rect class="device-control" data-control="enter" data-held=lit(&held, "enter") x="108" y="26" width="16" height="19" rx="2" />
            <rect class="device-control" data-control="space" data-held=lit(&held, "space") x="40" y="48" width="56" height="8" rx="2" />
            <rect class="device-control" data-control="navigation" data-held=lit(&held, "navigation") x="130" y="15" width="28" height="41" rx="2" />
        </svg>
    }
    .into_view()
}

/// A mouse: its buttons, and a dot that follows it.
fn mouse_picture(held: Memo<Vec<String>>, cursor: Memo<(f64, f64)>) -> View {
    let dot = move || cursor.with(|c| format!("translate({:.1}px, {:.1}px)", c.0 * 14.0, c.1 * 16.0));
    view! {
        <svg class="device-picture" viewBox="0 0 60 90" aria-hidden="true">
            <rect class="device-body" x="6" y="2" width="48" height="86" rx="24" />
            <path class="device-control" data-control="left" data-held=lit(&held, "left") d="M28 4v30H8v-8C8 14 16 5 28 4z" />
            <path class="device-control" data-control="right" data-held=lit(&held, "right") d="M32 4v30h20v-8C52 14 44 5 32 4z" />
            <rect class="device-control" data-control="middle" data-held=lit(&held, "middle") x="27" y="12" width="6" height="12" rx="3" />
            <rect class="device-control" data-control="side" data-held=lit(&held, "side") x="2" y="40" width="5" height="14" rx="2" />
            <circle class="device-dot" data-testid="device-dot" cx="30" cy="62" r="4" style:transform=dot />
        </svg>
    }
    .into_view()
}

/// The devices used since this launch began, each drawn with what is held on
/// it now: a test that the controller is found and works. Until one is used,
/// a line asking for a press; nothing at all with nothing connected.
fn device_panel_view(pads: Signal<Pads>) -> impl IntoView {
    let ids = create_memo(move |_| pads.with(|p| p.shown().into_iter().map(|s| s.id).collect::<Vec<_>>()));
    let any = create_memo(move |_| pads.with(Pads::any_connected));
    move || {
        any.get().then(|| view! {
            <div class="device-panel" data-testid="device-panel" aria-label=t::games_pads_label>
                <For each=move || ids.get() key=|id| id.clone() let:id>
                    {device_view(pads, id)}
                </For>
                {move || ids.with(Vec::is_empty).then(|| view! {
                    <p class="device-hint" data-testid="device-hint">{move || t::games_devices_hint()}</p>
                })}
            </div>
        })
    }
}

fn device_view(pads: Signal<Pads>, id: String) -> impl IntoView {
    let shown = {
        let id = id.clone();
        create_memo(move |_| pads.with(|p| p.shown().into_iter().find(|s| s.id == id)))
    };
    let field = move |f: fn(&Shown) -> Vec<String>| create_memo(move |_| shown.with(|s| s.as_ref().map(f).unwrap_or_default()));
    let held = field(|s| s.held.clone());
    let sticks = create_memo(move |_| shown.with(|s| s.as_ref().map(|s| s.sticks).unwrap_or_default()));
    let cursor = create_memo(move |_| shown.with(|s| s.as_ref().map(|s| s.cursor).unwrap_or_default()));
    let kind = create_memo(move |_| shown.with(|s| s.as_ref().map(|s| s.kind.clone()).unwrap_or_default()));
    let present = move || shown.with(|s| s.as_ref().is_some_and(|s| s.present).to_string());
    let label = move || match shown.with(|s| s.as_ref().and_then(|s| s.label)) {
        Some(n) => t::games_pad_name(n as i64),
        None if kind.get() == "keyboard" => t::games_device_keyboard(),
        None if kind.get() == "mouse" => t::games_device_mouse(),
        None => String::new(),
    };
    view! {
        <figure class="device" data-testid="device" data-id=id data-kind=move || kind.get() data-present=present>
            {move || match kind.get().as_str() {
                "keyboard" => keyboard_picture(held),
                "mouse" => mouse_picture(held, cursor),
                other => pad_picture(other.to_string(), held, sticks),
            }}
            <figcaption class="device-name">{label}</figcaption>
        </figure>
    }
}

/// What's said under the track, for the steps that take long enough to say so.
fn track_note(phase: &str, spotlight: bool) -> View {
    match phase {
        "waking_vm" => waking_view(spotlight),
        "reconfiguring_gpu" => view! {
            <p class="launch-eta">{move || t::games_resizing()}</p>
        }
        .into_view(),
        _ => ().into_view(),
    }
}

/// The prompts and failures, in place of the track. Nothing for a phase on it.
fn prompt_view(
    s: LaunchSession,
    on_confirm: Callback<()>,
    on_cancel: Callback<()>,
    on_replace: Option<Callback<()>>,
    on_resume: Option<Callback<()>>,
) -> View {
    let reason = s.reason.clone().unwrap_or_default();
    match s.phase.as_str() {
        "pending_confirmation" => view! {
            <p class="launch-step">{reason.clone()}</p>
            {(!s.blocked_by.is_empty()).then(|| view! {
                <p class="launch-blocked" data-testid="launch-blocked">
                    {let blocked = s.blocked_by.clone(); move || crate::components::details_page::in_use_by(&blocked)}
                </p>
            })}
            <div class="launch-actions">
                <button class="launch-confirm" data-testid="launch-confirm" data-nav="confirm"
                    on:click=move |_| on_confirm.call(())>{move || t::details_suspend_it()}</button>
                <button class="launch-cancel" data-testid="launch-cancel" data-nav="cancel"
                    on:click=move |_| on_cancel.call(())>{move || t::common_cancel()}</button>
            </div>
        }.into_view(),
        "app_running" => {
            let running = {
                let reason = reason.clone();
                move || if reason.is_empty() { t::details_something() } else { reason.clone() }
            };
            let quit_label = {
                let reason = reason.clone();
                move || {
                    if reason.is_empty() { t::details_quit_and_play() } else { t::details_quit_app_and_play(reason.clone()) }
                }
            };
            view! {
                <p class="launch-step">{let running = running.clone(); move || t::details_still_running(running())}</p>
                <div class="launch-actions">
                    {on_resume.map(|resume| view! {
                        <button class="launch-confirm" data-testid="launch-resume" data-nav="resume"
                            on:click=move |_| resume.call(())>{move || t::details_go_back_to(running())}</button>
                    })}
                    <button class="launch-cancel" data-testid="launch-replace" data-nav="replace"
                        on:click=move |_| {
                            if let Some(replace) = on_replace { replace.call(()) }
                        }>{quit_label}</button>
                    <button class="launch-cancel" data-testid="launch-cancel" data-nav="cancel"
                        on:click=move |_| on_cancel.call(())>{move || t::common_cancel()}</button>
                </div>
            }.into_view()
        }
        "failed" => view! {
            <p class="launch-step">{move || t::games_launch_failed(reason.clone())}</p>
            <div class="launch-actions">
                <button class="launch-cancel" data-testid="launch-cancel" data-nav="cancel"
                    on:click=move |_| on_cancel.call(())>{move || t::details_close()}</button>
            </div>
        }.into_view(),
        _ => ().into_view(),
    }
}

/// Full-screen launch screen, driven entirely by `session`.
///
/// The game's art starts out of focus and sharpens as each phase passes, so the
/// wait itself shows how far along things are and ends on the game. Prompts and
/// failures keep the art soft behind them. Their buttons use `data-nav`, so the
/// remote reaches them the same way the mouse does.
///
/// With a `poster` it's the spotlight instead, for a game going in from its
/// page: the room is dark, the poster waits lit on the left (the launch stage
/// brought it there), and the same steps and prompts sit beside it.
#[component]
pub fn LaunchOverlay(
    #[prop(into)]
    session: Signal<Option<LaunchSession>>,
    on_confirm: Callback<()>,
    on_cancel: Callback<()>,
    /// Stop what's running and start this instead.
    #[prop(optional)]
    on_replace: Option<Callback<()>>,
    /// Go back to what's running. Absent when it isn't known what that is.
    #[prop(optional)]
    on_resume: Option<Callback<()>>,
    /// The game's picture, for the spotlight layout.
    #[prop(optional)]
    poster: Option<String>,
    /// The pads, keyboards and mice the TV sees, to test them while waiting.
    #[prop(optional, into)]
    pads: Option<Signal<Pads>>,
) -> impl IntoView {
    // Built once per launch, not per message, so the art can sharpen and drift
    // and the track tick off, rather than each step starting afresh.
    let item = create_memo(move |_| session.with(|s| s.as_ref().map(|s| s.item_id.clone())));
    let phase = create_memo(move |_| session.with(|s| s.as_ref().map(|s| s.phase.clone()).unwrap_or_default()));
    let on_track = create_memo(move |_| step_states(&phase.get()).is_some());
    move || {
        item.get().map(|_| {
            let target = launch_target();
            let title = target.as_ref().map(|t| t.title.clone()).unwrap_or_default();
            let backdrop = target.as_ref().and_then(|t| t.backdrop.clone());
            let logo = target.as_ref().and_then(|t| t.logo.clone());
            let spotlight = poster.is_some();
            view! {
                <div class="launch-overlay" class:spotlight=spotlight data-testid="launch-overlay">
                    {match (&poster, backdrop) {
                        // A game with no picture waits with none.
                        (Some(src), _) if src.is_empty() => ().into_view(),
                        // Framed, so it can drift inside the place the launch stage brought it to.
                        (Some(src), _) => view! {
                            <div class="launch-poster">
                                <img class="launch-poster-img" data-testid="launch-poster" src=src.clone() alt="" />
                            </div>
                        }.into_view(),
                        (None, Some(src)) => view! {
                            <img class="launch-art" data-testid="launch-art" src=src
                                 style=move || format!("filter: blur({}px)", blur_for_phase(&phase.get())) />
                        }.into_view(),
                        (None, None) => view! { <div class="launch-art launch-art-empty" /> }.into_view(),
                    }}
                    <div class="launch-panel">
                        {match logo {
                            Some(src) => view! { <img class="launch-logo" src=src alt=title.clone() /> }.into_view(),
                            None => view! { <h1 class="launch-title" data-testid="launch-title">{title.clone()}</h1> }.into_view(),
                        }}
                        {move || session.get().map(|s| prompt_view(s, on_confirm, on_cancel, on_replace, on_resume))}
                        {move || on_track.get().then(|| track_view(phase))}
                        {move || track_note(&phase.get(), spotlight)}
                        {move || on_track.get().then(|| pads.map(device_panel_view))}
                    </div>
                </div>
            }
        })
    }
}
