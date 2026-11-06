use crate::launch_flow::{blur_for_phase, launch_target};
use crate::model::LaunchSession;
use leptos::*;

/// What's happening, in terms of the machine you can picture rather than the
/// parts of it. Empty for phases with their own branch, or unknown phases.
fn step_label(phase: &str) -> &'static str {
    match phase {
        "allocating" => "Getting the graphics card ready",
        "reconfiguring_gpu" => "Resizing the graphics card’s share. This takes a few minutes.",
        "waking_vm" => "Waking the gaming PC. This takes about a minute and a half.",
        "starting_stream" => "Waiting for the gaming PC",
        "connecting" => "Connecting",
        _ => "",
    }
}

/// Full-screen launch screen, driven entirely by `session`.
///
/// The game's art starts out of focus and sharpens as each phase passes, so the
/// wait itself shows how far along things are and ends on the game. Prompts and
/// failures keep the art soft behind them. Their buttons use `data-nav`, so the
/// remote reaches them the same way the mouse does.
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
) -> impl IntoView {
    move || {
        session.get().map(|s| {
            let phase = s.phase.clone();
            let reason = s.reason.clone().unwrap_or_default();
            let target = launch_target();
            let title = target.as_ref().map(|t| t.title.clone()).unwrap_or_default();
            let backdrop = target.as_ref().and_then(|t| t.backdrop.clone());
            let logo = target.as_ref().and_then(|t| t.logo.clone());
            let blur = blur_for_phase(&phase);
            view! {
                <div class="launch-overlay" data-testid="launch-overlay">
                    {match backdrop {
                        Some(src) => view! {
                            <img class="launch-art" data-testid="launch-art" src=src
                                 style=format!("filter: blur({blur}px)") />
                        }.into_view(),
                        None => view! { <div class="launch-art launch-art-empty" /> }.into_view(),
                    }}
                    <div class="launch-panel">
                        {match logo {
                            Some(src) => view! { <img class="launch-logo" src=src alt=title.clone() /> }.into_view(),
                            None => view! { <h1 class="launch-title" data-testid="launch-title">{title.clone()}</h1> }.into_view(),
                        }}
                        {match phase.as_str() {
                            "pending_confirmation" => view! {
                                <p class="launch-step">{reason.clone()}</p>
                                {(!s.blocked_by.is_empty()).then(|| view! {
                                    <p class="launch-blocked" data-testid="launch-blocked">
                                        {format!("In use by {}", s.blocked_by.join(" and "))}
                                    </p>
                                })}
                                <div class="launch-actions">
                                    <button class="launch-confirm" data-testid="launch-confirm" data-nav="confirm"
                                        on:click=move |_| on_confirm.call(())>"Suspend it"</button>
                                    <button class="launch-cancel" data-testid="launch-cancel" data-nav="cancel"
                                        on:click=move |_| on_cancel.call(())>"Cancel"</button>
                                </div>
                            }.into_view(),
                            "app_running" => {
                                let running = if reason.is_empty() {
                                    "Something".to_string()
                                } else {
                                    reason.clone()
                                };
                                let resume_label = format!("Go back to {running}");
                                let quit_label = if reason.is_empty() {
                                    "Quit it and play".to_string()
                                } else {
                                    format!("Quit {reason} and play")
                                };
                                view! {
                                    <p class="launch-step">{format!("{running} is still running.")}</p>
                                    <div class="launch-actions">
                                        {on_resume.map(|resume| view! {
                                            <button class="launch-confirm" data-testid="launch-resume" data-nav="resume"
                                                on:click=move |_| resume.call(())>{resume_label.clone()}</button>
                                        })}
                                        <button class="launch-cancel" data-testid="launch-replace" data-nav="replace"
                                            on:click=move |_| {
                                                if let Some(replace) = on_replace { replace.call(()) }
                                            }>{quit_label}</button>
                                        <button class="launch-cancel" data-testid="launch-cancel" data-nav="cancel"
                                            on:click=move |_| on_cancel.call(())>"Cancel"</button>
                                    </div>
                                }.into_view()
                            }
                            "failed" => view! {
                                <p class="launch-step">{format!("Launch failed: {reason}")}</p>
                                <div class="launch-actions">
                                    <button class="launch-cancel" data-testid="launch-cancel" data-nav="cancel"
                                        on:click=move |_| on_cancel.call(())>"Close"</button>
                                </div>
                            }.into_view(),
                            p => view! {
                                <p class="launch-step" data-testid="launch-spinner">{step_label(p)}</p>
                            }.into_view(),
                        }}
                    </div>
                </div>
            }
        })
    }
}
