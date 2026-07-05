use home_player_web::components::launch_overlay::LaunchOverlay;
use home_player_web::model::{Action, ActionType, LaunchSession};
use leptos::*;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// RAII guard that automatically removes a DOM container on drop.
/// Ensures panic-safe cleanup so failed tests don't leak DOM nodes.
struct ContainerGuard {
    container: web_sys::HtmlElement,
}

impl ContainerGuard {
    fn new(container: web_sys::HtmlElement) -> Self {
        ContainerGuard { container }
    }

    fn element(&self) -> &web_sys::HtmlElement {
        &self.container
    }
}

impl Drop for ContainerGuard {
    fn drop(&mut self) {
        let doc = web_sys::window().unwrap().document().unwrap();
        let _ = doc.body().unwrap().remove_child(&self.container);
    }
}

fn session(phase: &str) -> LaunchSession {
    LaunchSession {
        msg_type: "launch_session".into(),
        item_id: "gamesync:7".into(),
        phase: phase.into(),
        reason: Some("blocked by active session on gaming-2".into()),
        blocked_by: vec!["gaming-2".into()],
        action: (phase == "ready").then(|| Action {
            action_type: ActionType::Moonlight,
            value: "gaming\tElden Ring".into(),
        }),
    }
}

fn mount_container() -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc
        .create_element("div")
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    container
}

/// Mounts `LaunchOverlay` with an `RwSignal<Option<LaunchSession>>` seeded to `initial`
/// and no-op confirm/cancel callbacks; returns a guard containing the container to query against.
fn mount_overlay(initial: Option<LaunchSession>) -> ContainerGuard {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        let sig = create_rw_signal(initial.clone());
        view! {
            <LaunchOverlay session=sig on_confirm=Callback::new(|_| {}) on_cancel=Callback::new(|_| {}) />
        }
    });
    ContainerGuard::new(container)
}

/// Container + signal + fired-flags returned by `mount_overlay_with_signal`.
struct MountedOverlay {
    guard: ContainerGuard,
    session: RwSignal<Option<LaunchSession>>,
    confirmed: Rc<Cell<bool>>,
    cancelled: Rc<Cell<bool>>,
}

impl MountedOverlay {
    fn container(&self) -> &web_sys::HtmlElement {
        self.guard.element()
    }
}

/// Like `mount_overlay` but also hands back the signal (for driving updates)
/// and `Rc<Cell<bool>>` flags recording whether confirm/cancel fired.
fn mount_overlay_with_signal(initial: Option<LaunchSession>) -> MountedOverlay {
    let container = mount_container();
    let sig = create_rw_signal(initial);
    let confirmed = Rc::new(Cell::new(false));
    let cancelled = Rc::new(Cell::new(false));
    let confirmed_clone = confirmed.clone();
    let cancelled_clone = cancelled.clone();
    leptos::mount_to(container.clone(), move || {
        view! {
            <LaunchOverlay
                session=sig
                on_confirm=Callback::new(move |_| confirmed_clone.set(true))
                on_cancel=Callback::new(move |_| cancelled_clone.set(true)) />
        }
    });
    MountedOverlay { guard: ContainerGuard::new(container), session: sig, confirmed, cancelled }
}

#[wasm_bindgen_test]
fn overlay_hidden_when_no_session() {
    let guard = mount_overlay(None);
    assert!(guard.element().query_selector(".launch-overlay").unwrap().is_none());
}

#[wasm_bindgen_test]
fn overlay_shows_allocating_step() {
    let guard = mount_overlay(Some(session("allocating")));
    let step = guard.element().query_selector(".launch-step").unwrap().unwrap();
    assert!(step.text_content().unwrap().contains("Allocating GPU"));
    assert!(guard.element().query_selector(".launch-spinner").unwrap().is_some());
}

#[wasm_bindgen_test]
fn overlay_shows_reconfigure_step() {
    let guard = mount_overlay(Some(session("reconfiguring_gpu")));
    let step = guard.element().query_selector(".launch-step").unwrap().unwrap();
    assert!(step.text_content().unwrap().contains("Reconfiguring GPU"));
}

#[wasm_bindgen_test]
fn overlay_shows_waking_vm_step() {
    let guard = mount_overlay(Some(session("waking_vm")));
    let step = guard.element().query_selector(".launch-step").unwrap().unwrap();
    assert!(step.text_content().unwrap().contains("Waking VM"));
}

#[wasm_bindgen_test]
fn overlay_shows_starting_stream_step() {
    let guard = mount_overlay(Some(session("starting_stream")));
    let step = guard.element().query_selector(".launch-step").unwrap().unwrap();
    assert!(step.text_content().unwrap().contains("Starting stream"));
}

#[wasm_bindgen_test]
fn overlay_pending_shows_confirm_and_cancel() {
    let guard = mount_overlay(Some(session("pending_confirmation")));
    assert!(guard.element().query_selector(".launch-confirm").unwrap().is_some());
    assert!(guard.element().query_selector(".launch-cancel").unwrap().is_some());
    let text = guard
        .element()
        .query_selector(".launch-overlay")
        .unwrap()
        .unwrap()
        .text_content()
        .unwrap();
    assert!(text.contains("gaming-2"));
}

#[wasm_bindgen_test]
fn overlay_pending_no_spinner() {
    let guard = mount_overlay(Some(session("pending_confirmation")));
    assert!(guard.element().query_selector(".launch-spinner").unwrap().is_none());
}

#[wasm_bindgen_test]
fn overlay_failed_shows_reason_and_close() {
    let guard = mount_overlay(Some(session("failed")));
    let text = guard
        .element()
        .query_selector(".launch-overlay")
        .unwrap()
        .unwrap()
        .text_content()
        .unwrap();
    assert!(text.contains("gaming-2"));
    let close_btn = guard.element().query_selector(".launch-cancel").unwrap().unwrap();
    assert_eq!(close_btn.text_content().unwrap(), "Close");
}

#[wasm_bindgen_test]
fn confirm_button_fires_on_confirm() {
    let m = mount_overlay_with_signal(Some(session("pending_confirmation")));
    let btn = m
        .container()
        .query_selector(".launch-confirm")
        .unwrap()
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    btn.click();
    assert!(m.confirmed.get());
    assert!(!m.cancelled.get());
}

#[wasm_bindgen_test]
fn cancel_button_fires_on_cancel() {
    let m = mount_overlay_with_signal(Some(session("pending_confirmation")));
    let btn = m
        .container()
        .query_selector(".launch-cancel")
        .unwrap()
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    btn.click();
    assert!(m.cancelled.get());
    assert!(!m.confirmed.get());
}

#[wasm_bindgen_test]
fn overlay_reacts_to_signal_updates() {
    let m = mount_overlay_with_signal(Some(session("allocating")));
    assert!(m.container().query_selector(".launch-spinner").unwrap().is_some());
    m.session.set(None);
    assert!(m.container().query_selector(".launch-overlay").unwrap().is_none());
}
