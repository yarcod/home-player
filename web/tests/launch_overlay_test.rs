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
        profile: None,
        release_at: None,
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
    assert!(step.text_content().unwrap().contains("Getting the graphics card ready"));
    assert!(guard.element().query_selector("[data-testid=\"launch-spinner\"]").unwrap().is_some());
}

#[wasm_bindgen_test]
fn overlay_shows_reconfigure_step() {
    let guard = mount_overlay(Some(session("reconfiguring_gpu")));
    let step = guard.element().query_selector(".launch-step").unwrap().unwrap();
    assert!(step.text_content().unwrap().contains("Resizing the graphics card"));
}

#[wasm_bindgen_test]
fn overlay_shows_waking_vm_step() {
    let guard = mount_overlay(Some(session("waking_vm")));
    let step = guard.element().query_selector(".launch-step").unwrap().unwrap();
    assert!(step.text_content().unwrap().contains("Waking the gaming PC"));
}

#[wasm_bindgen_test]
fn overlay_shows_starting_stream_step() {
    let guard = mount_overlay(Some(session("starting_stream")));
    let step = guard.element().query_selector(".launch-step").unwrap().unwrap();
    assert!(step.text_content().unwrap().contains("Waiting for the gaming PC"));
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
    assert!(guard.element().query_selector("[data-testid=\"launch-spinner\"]").unwrap().is_none());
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
    assert!(m.container().query_selector("[data-testid=\"launch-spinner\"]").unwrap().is_some());
    m.session.set(None);
    assert!(m.container().query_selector(".launch-overlay").unwrap().is_none());
}

#[wasm_bindgen_test]
fn art_sharpens_as_the_launch_progresses() {
    use home_player_web::launch_flow::blur_for_phase;
    assert!(blur_for_phase("allocating") > blur_for_phase("waking_vm"));
    assert!(blur_for_phase("waking_vm") > blur_for_phase("starting_stream"));
    assert_eq!(blur_for_phase("connecting"), 0);
}

#[wasm_bindgen_test]
fn shows_the_games_art_and_title_from_its_target() {
    use home_player_web::launch_flow::{set_launch_target, LaunchTarget};
    set_launch_target(LaunchTarget {
        item_id: "gamesync:1".into(),
        title: "Portal".into(),
        backdrop: Some("http://b/art.jpg".into()),
        ..Default::default()
    });
    let guard = mount_overlay(Some(LaunchSession {
        msg_type: "launch_session".into(),
        item_id: "gamesync:1".into(),
        phase: "waking_vm".into(),
        reason: None,
        blocked_by: vec![],
        action: None,
        profile: None,
        release_at: None,
    }));
    let art = guard.element().query_selector("[data-testid=\"launch-art\"]").unwrap().unwrap();
    assert!(art.get_attribute("style").unwrap().contains("blur(14px)"));
    let title = guard.element().query_selector("[data-testid=\"launch-title\"]").unwrap().unwrap();
    assert_eq!(title.text_content().unwrap(), "Portal");
    set_launch_target(LaunchTarget::default());
}

#[wasm_bindgen_test]
fn app_running_names_it_and_offers_to_replace_it() {
    let guard = mount_overlay(Some(LaunchSession {
        msg_type: "launch_session".into(),
        item_id: "gamesync:1".into(),
        phase: "app_running".into(),
        reason: Some("Portal".into()),
        blocked_by: vec![],
        action: None,
        profile: None,
        release_at: None,
    }));
    let text = guard.element().text_content().unwrap();
    assert!(text.contains("Portal is still running."));
    let replace = guard.element().query_selector("[data-testid=\"launch-replace\"]").unwrap().unwrap();
    assert_eq!(replace.text_content().unwrap(), "Quit Portal and play");
}

#[wasm_bindgen_test]
fn app_running_with_nothing_known_is_still_clear() {
    let guard = mount_overlay(Some(LaunchSession {
        msg_type: "launch_session".into(),
        item_id: "gamesync:1".into(),
        phase: "app_running".into(),
        reason: None,
        blocked_by: vec![],
        action: None,
        profile: None,
        release_at: None,
    }));
    assert!(guard.element().text_content().unwrap().contains("Something is still running."));
}

fn game_session(phase: &str) -> LaunchSession {
    LaunchSession {
        msg_type: "launch_session".into(),
        item_id: "gamesync:1".into(),
        phase: phase.into(),
        reason: Some("blocked by active session on gaming-2".into()),
        blocked_by: vec!["gaming-2".into()],
        action: None,
        profile: None,
        release_at: None,
    }
}

/// Mounts the overlay in its spotlight layout, as a game's page goes in.
fn mount_spotlight(session: RwSignal<Option<LaunchSession>>) -> ContainerGuard {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        view! {
            <LaunchOverlay session poster="http://p/poster.jpg".to_string()
                on_confirm=Callback::new(|_| {}) on_cancel=Callback::new(|_| {}) />
        }
    });
    ContainerGuard::new(container)
}

#[wasm_bindgen_test]
fn spotlight_shows_poster_and_waking_hint() {
    use home_player_web::launch_flow::{set_launch_target, LaunchTarget};
    set_launch_target(LaunchTarget { item_id: "gamesync:1".into(), title: "Portal".into(), ..Default::default() });
    let session = create_rw_signal(Some(game_session("waking_vm")));
    let guard = mount_spotlight(session);
    let overlay = guard.element().query_selector(".launch-overlay.spotlight").unwrap().expect("the spotlight layout");
    let poster = overlay.query_selector("[data-testid=\"launch-poster\"]").unwrap().expect("the poster");
    assert_eq!(poster.get_attribute("src").as_deref(), Some("http://p/poster.jpg"));
    // No blurred backdrop behind it: the room is dark.
    assert!(overlay.query_selector("[data-testid=\"launch-art\"]").unwrap().is_none());
    let text = overlay.text_content().unwrap();
    assert!(text.contains("Portal"));
    assert!(text.contains("Waking the gaming PC"));
    assert!(text.contains("s left"), "waking counts down: {text}");
    let hint = overlay.query_selector("[data-testid=\"launch-hint\"]").unwrap().expect("the hint");
    assert_eq!(hint.text_content().as_deref(), Some("Back to pick another game. The PC keeps waking."));
    set_launch_target(LaunchTarget::default());
}

#[wasm_bindgen_test]
fn no_hint_after_waking() {
    let session = create_rw_signal(Some(game_session("connecting")));
    let guard = mount_spotlight(session);
    let text = guard.element().text_content().unwrap();
    assert!(text.contains("Starting the stream"), "{text}");
    assert!(guard.element().query_selector("[data-testid=\"launch-hint\"]").unwrap().is_none());
    // Only waking has a known length.
    assert!(!text.contains("s left"));
    session.set(Some(game_session("starting_stream")));
    assert!(guard.element().query_selector("[data-testid=\"launch-hint\"]").unwrap().is_none());
}

/// The stream is up and held behind home until the game itself shows.
#[wasm_bindgen_test]
fn the_spotlight_says_the_game_is_starting_once_the_stream_is_up() {
    let session = create_rw_signal(Some(game_session("starting_game")));
    let guard = mount_spotlight(session);
    let text = guard.element().text_content().unwrap();
    assert!(text.contains("Starting the game"), "{text}");
}

#[wasm_bindgen_test]
fn spotlight_keeps_the_prompts() {
    let session = create_rw_signal(Some(game_session("pending_confirmation")));
    let guard = mount_spotlight(session);
    let overlay = guard.element().query_selector(".launch-overlay.spotlight").unwrap().unwrap();
    assert!(overlay.query_selector("[data-nav=\"confirm\"]").unwrap().is_some());
    assert!(overlay.query_selector("[data-nav=\"cancel\"]").unwrap().is_some());
    assert!(overlay.text_content().unwrap().contains("In use by gaming-2"));
    session.set(Some(game_session("failed")));
    assert!(guard.element().query_selector("[data-nav=\"cancel\"]").unwrap().is_some());
}

#[wasm_bindgen_test]
fn a_game_with_no_picture_waits_without_one() {
    let session = create_rw_signal(Some(game_session("waking_vm")));
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        view! {
            <LaunchOverlay session poster=String::new()
                on_confirm=Callback::new(|_| {}) on_cancel=Callback::new(|_| {}) />
        }
    });
    let guard = ContainerGuard::new(container);
    assert!(guard.element().query_selector(".launch-overlay.spotlight").unwrap().is_some());
    assert!(guard.element().query_selector("img").unwrap().is_none());
}
