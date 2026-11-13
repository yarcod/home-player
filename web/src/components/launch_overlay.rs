use crate::components::pc_pill::{clock, now_s};
use crate::i18n::t;
use crate::launch_flow::{blur_for_phase, launch_target, step_label, step_states, waking_left, waking_since, STEPS};
use crate::model::LaunchSession;
use crate::pads::Pads;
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

/// A slot per gamepad the TV sees, lit once someone presses a button on it:
/// who's playing checks in while the PC gets ready. Nothing with no pads.
fn check_in_view(pads: Signal<Pads>) -> impl IntoView {
    // Keyed by slot, so a slot lighting up, or one joining, leaves the others
    // be: only its own pop plays.
    let connected = create_memo(move |_| pads.with(|p| p.connected.clone()));
    let lit = move |slot: u8| pads.with(|p| p.ready.contains(&slot));
    let waiting = move || pads.with(|p| p.connected.iter().any(|s| !p.ready.contains(s)));
    let any = create_memo(move |_| connected.with(|c| !c.is_empty()));
    move || {
        any.get().then(|| view! {
            <div class="pad-check-in" data-testid="pad-check-in">
                <ul class="pad-slots" aria-label=move || t::games_pads_label()>
                    <For each=move || connected.get() key=|slot| *slot let:slot>
                        <li class="pad-slot" data-slot=slot title=move || t::games_pad_label(slot as i64)
                            data-state=move || if lit(slot) { "ready" } else { "waiting" }>
                            <span class="pad-slot-name">{move || t::games_pad_name(slot as i64)}</span>
                            {move || lit(slot).then(|| view! { <span class="pad-slot-ready">{move || t::games_pad_ready()}</span> })}
                        </li>
                    </For>
                </ul>
                {move || waiting().then(|| view! { <p class="pad-hint">{move || t::games_pad_join_hint()}</p> })}
            </div>
        })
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
    /// The gamepads the TV sees, to check the players in while waiting.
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
                        {move || on_track.get().then(|| pads.map(check_in_view))}
                    </div>
                </div>
            }
        })
    }
}
