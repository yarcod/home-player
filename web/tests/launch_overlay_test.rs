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

/// Each step of the track as `(step, state)`, in order.
fn track(container: &web_sys::HtmlElement) -> Vec<(String, String)> {
    let steps = container.query_selector_all("[data-testid=\"launch-track\"] [data-step]").unwrap();
    (0..steps.length())
        .filter_map(|i| steps.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::Element>().ok())
        .map(|e| (e.get_attribute("data-step").unwrap_or_default(), e.get_attribute("data-state").unwrap_or_default()))
        .collect()
}

fn states(container: &web_sys::HtmlElement) -> Vec<String> {
    track(container).into_iter().map(|(_, state)| state).collect()
}

#[wasm_bindgen_test]
fn the_track_names_the_four_steps() {
    home_player_web::i18n::set_language("en");
    let guard = mount_overlay(Some(session("allocating")));
    let steps: Vec<String> = track(guard.element()).into_iter().map(|(step, _)| step).collect();
    assert_eq!(steps, vec!["gpu", "pc", "stream", "game"]);
    let text = guard.element().query_selector("[data-testid=\"launch-track\"]").unwrap().unwrap().text_content().unwrap();
    for label in ["Graphics card", "Gaming PC", "Stream", "Game"] {
        assert!(text.contains(label), "{label} in {text}");
    }
    // Each step has its picture.
    assert_eq!(guard.element().query_selector_all("[data-testid=\"launch-track\"] [data-step] svg").unwrap().length(), 4);
}

#[wasm_bindgen_test]
fn the_track_ticks_off_as_the_launch_goes() {
    use home_player_web::launch_flow::{step_states, StepState::*};
    assert_eq!(step_states("allocating"), Some([Active, Pending, Pending, Pending]));
    assert_eq!(step_states("reconfiguring_gpu"), Some([Active, Pending, Pending, Pending]));
    assert_eq!(step_states("waking_vm"), Some([Done, Active, Pending, Pending]));
    assert_eq!(step_states("starting_stream"), Some([Done, Active, Pending, Pending]));
    assert_eq!(step_states("ready"), Some([Done, Done, Active, Pending]));
    assert_eq!(step_states("connecting"), Some([Done, Done, Active, Pending]));
    assert_eq!(step_states("starting_game"), Some([Done, Done, Done, Active]));
    // Prompts and failures have no track: their words are what matters.
    for phase in ["pending_confirmation", "app_running", "failed", "anything"] {
        assert_eq!(step_states(phase), None, "{phase}");
    }
}

#[wasm_bindgen_test]
fn the_overlay_shows_where_the_launch_is_on_the_track() {
    let m = mount_overlay_with_signal(Some(session("allocating")));
    assert_eq!(states(m.container()), vec!["active", "pending", "pending", "pending"]);
    m.session.set(Some(session("waking_vm")));
    assert_eq!(states(m.container()), vec!["done", "active", "pending", "pending"]);
    m.session.set(Some(session("starting_game")));
    assert_eq!(states(m.container()), vec!["done", "done", "done", "active"]);
}

/// A PC already awake goes straight from the graphics card to the stream.
#[wasm_bindgen_test]
fn skipped_steps_are_done_at_once() {
    let m = mount_overlay_with_signal(Some(session("allocating")));
    m.session.set(Some(session("connecting")));
    assert_eq!(states(m.container()), vec!["done", "done", "active", "pending"]);
}

#[wasm_bindgen_test]
fn resizing_the_graphics_card_says_it_takes_a_while() {
    home_player_web::i18n::set_language("en");
    let guard = mount_overlay(Some(session("reconfiguring_gpu")));
    let text = guard.element().text_content().unwrap();
    assert!(text.contains("This takes a few minutes"), "{text}");
}

/// The wake has a known length, so it counts down under the track.
#[wasm_bindgen_test]
fn waking_counts_down_under_the_track() {
    home_player_web::i18n::set_language("en");
    let guard = mount_overlay(Some(session("waking_vm")));
    let eta = guard.element().query_selector("[data-testid=\"launch-eta\"]").unwrap().expect("the countdown");
    assert!(eta.text_content().unwrap().starts_with("About "), "{:?}", eta.text_content());
    assert!(eta.text_content().unwrap().ends_with(" s left"));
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
fn overlay_pending_no_track() {
    let guard = mount_overlay(Some(session("pending_confirmation")));
    assert!(guard.element().query_selector("[data-testid=\"launch-track\"]").unwrap().is_none());
}

#[wasm_bindgen_test]
fn overlay_failed_shows_reason_and_close() {
    home_player_web::i18n::set_language("en");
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
    assert!(m.container().query_selector("[data-testid=\"launch-track\"]").unwrap().is_some());
    m.session.set(None);
    assert!(m.container().query_selector(".launch-overlay").unwrap().is_none());
}

#[wasm_bindgen_test]
fn art_sharpens_as_the_launch_progresses() {
    use home_player_web::launch_flow::blur_for_phase;
    assert!(blur_for_phase("allocating") > blur_for_phase("waking_vm"));
    assert!(blur_for_phase("waking_vm") > blur_for_phase("starting_stream"));
    assert!(blur_for_phase("starting_stream") > blur_for_phase("ready"));
    assert_eq!(blur_for_phase("connecting"), 0);
    // Waiting for the game itself, the art is as sharp as it gets.
    assert_eq!(blur_for_phase("starting_game"), 0);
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
    home_player_web::i18n::set_language("en");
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
    home_player_web::i18n::set_language("en");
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
    home_player_web::i18n::set_language("en");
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
    assert_eq!(states(guard.element()), vec!["done", "active", "pending", "pending"]);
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
    assert_eq!(states(guard.element()), vec!["done", "done", "active", "pending"]);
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
    assert_eq!(states(guard.element()), vec!["done", "done", "done", "active"]);
}

#[wasm_bindgen_test]
fn spotlight_keeps_the_prompts() {
    home_player_web::i18n::set_language("en");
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

#[wasm_bindgen_test]
fn the_launch_screen_speaks_swedish_and_follows_the_language() {
    home_player_web::i18n::init("http://127.0.0.1:1");
    home_player_web::i18n::set_language("sv");
    let m = mount_overlay_with_signal(Some(session("pending_confirmation")));
    let confirm = m.container().query_selector("[data-testid=\"launch-confirm\"]").unwrap().unwrap();
    assert_eq!(confirm.text_content().unwrap(), "Pausa den");
    let cancel = m.container().query_selector("[data-testid=\"launch-cancel\"]").unwrap().unwrap();
    assert_eq!(cancel.text_content().unwrap(), "Avbryt");
    m.session.set(Some(session("allocating")));
    let text = m.container().query_selector("[data-testid=\"launch-track\"]").unwrap().unwrap().text_content().unwrap();
    assert!(text.contains("Grafikkort") && text.contains("Speldatorn") && text.contains("Spel"), "{text}");
    home_player_web::i18n::set_language("en");
    let text = m.container().query_selector("[data-testid=\"launch-track\"]").unwrap().unwrap().text_content().unwrap();
    assert!(text.contains("Graphics card") && text.contains("Gaming PC"), "{text}");
}
