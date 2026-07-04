use crate::model::LaunchSession;
use leptos::*;

/// Human-readable label for a progress phase; empty for phases handled by
/// their own branch (`pending_confirmation`, `failed`) or unknown phases.
fn step_label(phase: &str) -> &'static str {
    match phase {
        "allocating" => "Allocating GPU…",
        "reconfiguring_gpu" => "Reconfiguring GPU — this takes a few minutes",
        "waking_vm" => "Waking VM…",
        "starting_stream" => "Starting stream…",
        _ => "",
    }
}

/// Full-screen progress/consent overlay for a game launch (spec: GPU orchestration).
/// Driven entirely by `session`: `None` renders nothing; progress phases show a
/// spinner and step label; `pending_confirmation` asks whether to preempt a
/// blocking session; `failed` surfaces the reason with a dismiss button.
#[component]
pub fn LaunchOverlay(
    session: RwSignal<Option<LaunchSession>>,
    on_confirm: Callback<()>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    move || {
        session.get().map(|s| {
            let phase = s.phase.clone();
            let reason = s.reason.clone().unwrap_or_default();
            view! {
                <div class="launch-overlay" data-testid="launch-overlay">
                    <div class="launch-panel">
                        {match phase.as_str() {
                            "pending_confirmation" => view! {
                                <p class="launch-step">{reason.clone()}</p>
                                <div class="launch-actions">
                                    <button class="launch-confirm" data-testid="launch-confirm"
                                        on:click=move |_| on_confirm.call(())>"Suspend it"</button>
                                    <button class="launch-cancel" data-testid="launch-cancel"
                                        on:click=move |_| on_cancel.call(())>"Cancel"</button>
                                </div>
                            }.into_view(),
                            "failed" => view! {
                                <p class="launch-step">{format!("Launch failed: {reason}")}</p>
                                <button class="launch-cancel" data-testid="launch-cancel"
                                    on:click=move |_| on_cancel.call(())>"Close"</button>
                            }.into_view(),
                            p => view! {
                                <p class="launch-step">{step_label(p)}</p>
                                <div class="launch-spinner" data-testid="launch-spinner"></div>
                            }.into_view(),
                        }}
                    </div>
                </div>
            }
        })
    }
}
