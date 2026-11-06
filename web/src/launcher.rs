//! Runs the launch transitions: steps the state machine (see `transition`) and
//! carries out what it asks for, in order, on the stage above everything.
//!
//! The stage is a dark the lights go down to, a flyer (the picture being
//! launched), a line beneath it while waiting, and a black that the rush ends on.
//! Films wait under their picture; games wait in the spotlight, which the launch
//! overlay draws beside the flyer.

use crate::bridge;
use crate::components::details_page::{self, Opening, PlayFrom};
use crate::model::Item;
use crate::motion::{self, Level, Rect};
use crate::transition::{timeout_ms, Effect, Event, Kind, Phase, Transition};
use leptos::*;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

/// What fades away under a launch or a details page, and comes back after.
const HOME_LAYERS: &str = "#home-player-root > .wall, #home-player-root > .hero-stage, \
                           #home-player-root > .rows, #home-player-root > .rail";
/// The page around the poster fades this long as it lifts away.
const PAGE_OUT_MS: u32 = 380;
const HOME_IN_MS: u32 = 300;
/// The waiting picture's slow drift towards you.
const DRIFT_MS: u32 = 9_000;
/// The flyer's corners, as a card's, in rem.
const RADIUS_REM: f64 = 1.8;
/// A game's poster glides to the spotlight this long, once the lights are down.
const SPOT_MS: u32 = 520;
/// The spotlight's words fade in and out this long.
const SPOT_FADE_MS: u32 = 200;

/// Where a game's poster waits for its stream, on a screen `width` wide: the
/// same spot whichever game it is, so the wait always looks the same.
pub fn spot_rect(width: f64) -> Rect {
    let rem = width / 192.0;
    Rect { left: 34.0 * rem, top: 24.0 * rem, width: 40.0 * rem, height: 60.0 * rem }
}

pub fn home_layers() -> Vec<web_sys::Element> {
    let Ok(list) = gloo_utils::document().query_selector_all(HOME_LAYERS) else {
        return Vec::new();
    };
    (0..list.length())
        .filter_map(|i| list.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::Element>().ok())
        .collect()
}

fn stage_el(selector: &str) -> Option<web_sys::HtmlElement> {
    gloo_utils::document()
        .query_selector(selector)
        .ok()
        .flatten()
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
}

/// The line under the waiting picture: "Starting", or why it couldn't.
#[derive(Clone, PartialEq)]
pub struct Note {
    pub text: String,
    pub error: bool,
    /// Its top edge and horizontal centre (its left edge when `beside`), in px.
    pub top: f64,
    pub centre: f64,
    /// Beside a game's poster rather than under the picture, so aligned left.
    pub beside: bool,
}

/// Where a launch's picture is on screen when Play is pressed.
#[derive(Clone, Default)]
pub struct Source {
    /// The picture, exactly as drawn there.
    pub picture: Option<String>,
    /// Its box. None when it isn't on screen: the picture then appears in the
    /// middle rather than flying from anywhere.
    pub rect: Option<Rect>,
    /// The transform and clip it's drawn with inside `rect`, if any.
    pub pose: Option<(String, String)>,
    /// The picture's shape when there's no rect to take it from.
    pub landscape: bool,
    /// What to hide while the flyer carries its picture (the card it lifts off).
    pub hide: Option<web_sys::HtmlElement>,
}

/// What a launch carries across the stage, and where to.
#[derive(Clone)]
struct Flight {
    /// The film to load under the transition, and whether from the start. A
    /// game has none: its launch is already under way.
    film: Option<(String, bool)>,
    picture: Option<String>,
    /// The box the flyer is laid out in, and the pose it starts in there.
    start: Rect,
    pose: Option<(String, String)>,
    /// Nowhere to fly from: fade in at the waiting spot.
    appear: bool,
    hide: Option<web_sys::HtmlElement>,
    wait: Rect,
}

/// The launch in progress and everything it drives. Copy, so every handler can
/// hold one.
#[derive(Clone, Copy)]
pub struct Launcher {
    transition: RwSignal<Transition>,
    pub phase: Memo<Phase>,
    playing: RwSignal<Option<String>>,
    /// The film loading out of sight under the transition.
    pub held: RwSignal<bool>,
    pub from_start: RwSignal<bool>,
    details: RwSignal<Option<Opening>>,
    pub note: RwSignal<Option<Note>>,
    flight: StoredValue<Option<Flight>>,
    /// A game waiting in the spotlight: its picture, for the launch overlay.
    pub spotlight: RwSignal<Option<String>>,
    /// Lets a game's launch go when it is abandoned or fails: keeps or cancels
    /// its claim, and stops holding the stream's window. Taken, so once.
    abandon: StoredValue<Option<Rc<dyn Fn(bool)>>>,
    /// Moonlight was spawned for this game's launch.
    spawned: StoredValue<bool>,
    /// Bumped per launch and on abandoning one, so a motion finishing late for
    /// an abandoned launch can't step the next.
    run: StoredValue<u32>,
    timer: StoredValue<u32>,
}

impl Launcher {
    pub fn new(playing: RwSignal<Option<String>>, details: RwSignal<Option<Opening>>) -> Self {
        let transition = create_rw_signal(Transition::idle());
        let phase = create_memo(move |_| transition.with(|t| t.phase.clone()));
        let launcher = Self {
            transition,
            phase,
            playing,
            held: create_rw_signal(false),
            from_start: create_rw_signal(false),
            details,
            note: create_rw_signal(None),
            flight: store_value(None),
            spotlight: create_rw_signal(None),
            abandon: store_value(None),
            spawned: store_value(false),
            run: store_value(0),
            timer: store_value(0),
        };
        // The film was closed: the launch is over. A game's ends with its stream.
        create_effect(move |_| {
            let film = transition.with_untracked(|t| t.kind == Kind::Film);
            if playing.get().is_none() && film && phase.get_untracked() == Phase::Content {
                transition.set(Transition::idle());
                launcher.from_start.set(false);
            }
        });
        launcher
    }

    /// A launch is on screen and owns the remote: Back abandons it.
    pub fn active(&self) -> bool {
        !matches!(self.phase.get_untracked(), Phase::Idle | Phase::Content)
    }

    /// Go into `item` (a film or episode with a stream), its picture flying from
    /// where `source` says it is on screen now.
    pub fn play_film(&self, item: &Item, from: PlayFrom, source: Source) {
        if self.phase.get_untracked() != Phase::Idle {
            return;
        }
        let (width, height) = motion::viewport();
        let aspect = match source.rect {
            Some(r) => r.width / r.height.max(1.0),
            None if source.landscape => 16.0 / 9.0,
            None => 2.0 / 3.0,
        };
        let wait = motion::wait_spot(aspect, width, height);
        self.flight.set_value(Some(Flight {
            film: Some((item.action.value.clone(), from == PlayFrom::Start)),
            picture: source.picture,
            start: source.rect.unwrap_or(wait),
            pose: source.pose,
            appear: source.rect.is_none(),
            hide: source.hide,
            wait,
        }));
        self.run.update_value(|r| *r = r.wrapping_add(1));
        self.send(Event::Pressed(Kind::Film));
    }

    /// Go into a game from its page: the lights go down around its picture,
    /// which glides to the spotlight to wait for the stream (`Event::Ready`).
    /// `abandon` lets the launch go if it is backed out of or fails; it is told
    /// whether Moonlight had been spawned for it (and has now been stopped).
    pub fn play_game(&self, source: Source, abandon: Rc<dyn Fn(bool)>) {
        if self.phase.get_untracked() != Phase::Idle {
            return;
        }
        let spot = spot_rect(motion::viewport().0);
        self.flight.set_value(Some(Flight {
            film: None,
            picture: source.picture,
            start: source.rect.unwrap_or(spot),
            pose: source.pose,
            appear: source.rect.is_none(),
            hide: source.hide,
            wait: spot,
        }));
        self.abandon.set_value(Some(abandon));
        self.spawned.set_value(false);
        self.run.update_value(|r| *r = r.wrapping_add(1));
        self.send(Event::Pressed(Kind::Game));
    }

    /// A game's launch is between Play and its stream showing, or failed to.
    pub fn game_waiting(&self) -> bool {
        self.kind() == Kind::Game && self.active()
    }

    /// A game's launch is on its way to the spotlight or waiting there: one a
    /// stream may still be started for.
    pub fn game_holding(&self) -> bool {
        self.kind() == Kind::Game && matches!(self.phase.get_untracked(), Phase::Lifting | Phase::Holding)
    }

    /// Moonlight is to be started for the game waiting. Returns the launch's
    /// token, for `still_launching` and `stream_spawned`.
    pub fn dispatch_token(&self) -> u32 {
        self.run.get_value()
    }

    /// Moonlight is being spawned for the launch `token` names: from now on,
    /// letting it go stops that stream, and its start takes it in.
    pub fn stream_spawned(&self, token: u32) {
        if self.run.get_value() == token {
            self.spawned.set_value(true);
        }
    }

    /// The launch a stream was dispatched for (`token`) is still waiting for it.
    pub fn still_launching(&self, token: u32) -> bool {
        self.run.get_value() == token && self.game_holding()
    }

    /// Moonlight says its stream started. Only one started for this launch
    /// takes it in.
    pub fn stream_started(&self) {
        if self.game_holding() && self.spawned.get_value() {
            self.send(Event::Ready);
        }
    }

    /// The kiosk was brought home, as from the in-game menu. A game shown over
    /// it left it on black; home comes back up.
    pub fn came_home(&self) {
        if self.kind() == Kind::Game && self.phase.get_untracked() == Phase::Content {
            self.lights_up();
        }
    }

    /// The game's stream ended. Once it had been revealed, home comes back up
    /// from the black the kiosk was left on; one that started and ended before
    /// it could be revealed goes home as Back does. One that never started is a
    /// failure, and says so (see `Event::Failed`).
    pub fn stream_ended(&self, started: bool) {
        if self.kind() != Kind::Game {
            return;
        }
        match self.phase.get_untracked() {
            Phase::Content => self.lights_up(),
            Phase::Lifting | Phase::Holding | Phase::Committing if started => self.send(Event::Back),
            _ => {}
        }
    }

    /// Out of a game shown over the kiosk: back to idle, and the dark and the
    /// black it was left on fade away to home.
    fn lights_up(&self) {
        self.transition.set(Transition::idle());
        self.run.update_value(|r| *r = r.wrapping_add(1));
        let run = self.run.get_value();
        for selector in [".launch-dark", ".launch-black"] {
            let Some(el) = stage_el(selector) else { continue };
            let this = *self;
            spawn_local(async move {
                motion::animate(&el, &[&[("opacity", "1")], &[("opacity", "0")]], HOME_IN_MS, "ease").await;
                if this.run.get_value() == run {
                    motion::cancel_all(&el);
                }
            });
        }
    }

    fn kind(&self) -> Kind {
        self.transition.with_untracked(|t| t.kind)
    }

    /// Let a game's launch go, at most once: stop a stream started for it,
    /// stop holding its window, and keep or cancel its claim (`abandon`).
    fn let_go(&self) {
        let abandon = self.abandon.try_update_value(|a| a.take()).flatten();
        if let Some(abandon) = abandon {
            let spawned = self.stop_own_stream();
            spawn_local(bridge::hold_front(false));
            abandon(spawned);
        }
    }

    /// Stop the Moonlight spawned for this launch, if any, and say whether there
    /// was one. Never one spawned before it, which may still be running a game.
    fn stop_own_stream(&self) -> bool {
        let spawned = self.spawned.get_value();
        if spawned {
            self.spawned.set_value(false);
            spawn_local(bridge::stop_stream());
        }
        spawned
    }

    /// The spotlight's words fade rather than cut as it goes. The overlay is
    /// taken down at once (its session may already be gone), so a copy of
    /// what it showed fades in its place, over whatever happens beneath.
    fn fade_spotlight(&self) {
        if self.spotlight.get_untracked().is_none() {
            return;
        }
        if let Some(overlay) = stage_el(".launch-overlay.spotlight") {
            if let Some(copy) = overlay.clone_node_with_deep(true).ok().and_then(|n| n.dyn_into::<web_sys::HtmlElement>().ok()) {
                // Only the words: the poster under it is the flyer's to move.
                if let Ok(Some(poster)) = copy.query_selector(".launch-poster") {
                    poster.remove();
                }
                let _ = copy.style().set_property("background", "transparent");
                let _ = copy.style().set_property("pointer-events", "none");
                copy.remove_attribute("data-testid").ok();
                if let Some(parent) = overlay.parent_node() {
                    let _ = parent.append_child(&copy);
                    spawn_local(async move {
                        motion::animate(&copy, &[&[("opacity", "1")], &[("opacity", "0")]], SPOT_FADE_MS, "ease").await;
                        copy.remove();
                    });
                }
            }
        }
        self.spotlight.set(None);
    }

    /// The held player gave up: the launch fails now rather than at its timeout.
    pub fn player_failed(&self, why: String) {
        self.send(Event::Failed(why));
    }

    /// The player asked to close. Mid-launch that is abandoning it.
    pub fn player_closed(&self) {
        if self.active() {
            self.send(Event::Back);
        } else {
            self.playing.set(None);
        }
    }

    /// Step the transition and carry out its effects, in order.
    pub fn send(&self, ev: Event) {
        let effects = self.transition.try_update(|t| t.step(ev)).unwrap_or_default();
        // The timeout only means something while holding.
        if self.phase.get_untracked() != Phase::Holding {
            self.timer.update_value(|t| *t = t.wrapping_add(1));
        }
        for effect in effects {
            self.execute(effect);
        }
    }

    fn execute(&self, effect: Effect) {
        let this = *self;
        let run = self.run.get_value();
        match effect {
            Effect::StartLoad => {
                let Some((url, from_start)) = self.flight.get_value().and_then(|f| f.film) else { return };
                self.held.set(true);
                self.from_start.set(from_start);
                self.playing.set(Some(url));
            }
            Effect::StartLift => spawn_local(async move { this.lift(run).await }),
            Effect::ShowWaiting if self.kind() == Kind::Game => {
                // The overlay takes over the spotlight, with the launch's real
                // steps. No timer: waking and resizing take as long as they take,
                // and the stream's own start has its timeout (see `start_stream`).
                let Some(flight) = self.flight.get_value() else { return };
                self.spotlight.set(Some(flight.picture.unwrap_or_default()));
            }
            Effect::ShowWaiting => {
                let Some(flight) = self.flight.get_value() else { return };
                self.note.set(Some(note_under(flight.wait, "Starting", false)));
                if motion::level() == Level::Full {
                    if let Some(img) = stage_el(".launch-flyer img") {
                        spawn_local(async move {
                            motion::animate(&img, &[&[("transform", "scale(1)")], &[("transform", "scale(1.04)")]], DRIFT_MS, "linear").await;
                        });
                    }
                }
                let token = self.timer.get_value().wrapping_add(1);
                self.timer.set_value(token);
                set_timeout(
                    move || {
                        if this.timer.get_value() == token && this.run.get_value() == run {
                            this.send(Event::Timeout);
                        }
                    },
                    std::time::Duration::from_millis(timeout_ms(Kind::Film) as u64),
                );
            }
            Effect::StartCommit => {
                self.note.set(None);
                self.fade_spotlight();
                spawn_local(async move { this.rush(run).await });
            }
            Effect::RevealContent if self.kind() == Kind::Game => {
                // The stream comes forward over the black; the kiosk stays on it
                // underneath, with home put back behind it for when the game ends.
                self.abandon.set_value(None);
                self.spawned.set_value(false);
                self.details.set(None);
                for layer in home_layers() {
                    motion::cancel_all(&layer);
                }
                self.show_source();
                hide_flyer();
                spawn_local(bridge::reveal());
            }
            Effect::RevealContent => {
                // Under the black: the page and the flyer go, home comes back
                // behind the player, and the film starts.
                self.held.set(false);
                self.details.set(None);
                for layer in home_layers() {
                    motion::cancel_all(&layer);
                }
                self.show_source();
                hide_flyer();
                if let Some(black) = stage_el(".launch-black") {
                    spawn_local(async move {
                        if motion::animate(&black, &[&[("opacity", "1")], &[("opacity", "0")]], motion::FADE_UP_MS, "ease-out").await {
                            motion::cancel_all(&black);
                        }
                    });
                }
            }
            Effect::AbortLoad if self.kind() == Kind::Game => {
                self.fade_spotlight();
                self.let_go();
            }
            Effect::AbortLoad => {
                self.playing.set(None);
                self.held.set(false);
                self.from_start.set(false);
            }
            Effect::ReturnHome => {
                self.fade_spotlight();
                if self.kind() == Kind::Game {
                    self.let_go();
                }
                self.run.update_value(|r| *r = r.wrapping_add(1));
                let run = self.run.get_value();
                // After a timeout nothing aborted the load.
                if self.held.get_untracked() {
                    self.playing.set(None);
                    self.held.set(false);
                }
                self.from_start.set(false);
                self.note.set(None);
                // Read before the page goes: its cleanup puts home back at once.
                let layers: Vec<_> = home_layers()
                    .into_iter()
                    .map(|l| {
                        let seen = motion::computed(&l, "opacity").unwrap_or_else(|| "0".into());
                        (l, seen)
                    })
                    .collect();
                self.details.set(None);
                self.show_source();
                for (layer, seen) in layers {
                    motion::cancel_all(&layer);
                    spawn_local(async move {
                        if motion::animate(&layer, &[&[("opacity", &seen)], &[("opacity", "1")]], HOME_IN_MS, "ease").await {
                            motion::cancel_all(&layer);
                        }
                    });
                }
                // The flyer and any dark or black fade with it rather than cutting.
                for selector in [".launch-flyer", ".launch-dark", ".launch-black"] {
                    let Some(el) = stage_el(selector) else { continue };
                    let seen = motion::computed(&el, "opacity").unwrap_or_else(|| "0".into());
                    let shown = selector != ".launch-flyer" || el.style().get_property_value("display").ok().as_deref() == Some("block");
                    let base = if selector == ".launch-flyer" {
                        motion::computed(&el, "transform").map(|t| (t, motion::computed(&el, "clip-path")))
                    } else {
                        None
                    };
                    motion::cancel_all(&el);
                    if !shown {
                        continue;
                    }
                    // Hold the flyer where it was, which cancelling just undid.
                    if let Some((transform, clip)) = base {
                        let _ = el.style().set_property("transform", &transform);
                        if let Some(clip) = clip {
                            let _ = el.style().set_property("clip-path", &clip);
                        }
                    }
                    let flyer = selector == ".launch-flyer";
                    spawn_local(async move {
                        motion::animate(&el, &[&[("opacity", &seen)], &[("opacity", "0")]], HOME_IN_MS, "ease").await;
                        // A newer launch has already reset the stage for itself.
                        if this.run.get_value() == run {
                            motion::cancel_all(&el);
                            if flyer {
                                hide_flyer();
                            }
                        }
                    });
                }
            }
            Effect::ShowError(msg) => {
                let Some(flight) = self.flight.get_value() else { return };
                let game = self.kind() == Kind::Game;
                if game {
                    // The poster comes back from behind the overlay to say why.
                    // A Moonlight connecting late must not take the screen over the reason.
                    self.fade_spotlight();
                    self.stop_own_stream();
                    spawn_local(bridge::hold_front(false));
                }
                // Stop any rush where it is and bring the picture back, so the
                // reason shows beside it rather than under a black screen.
                self.run.update_value(|r| *r = r.wrapping_add(1));
                let radius = RADIUS_REM * motion::viewport().0 / 192.0;
                if let Some(flyer) = stage_el(".launch-flyer") {
                    let seen = motion::computed(&flyer, "transform");
                    motion::cancel_all(&flyer);
                    let wait = motion::pose(flight.start, flight.wait, radius, 1.0);
                    let _ = flyer.style().set_property("transform", &wait.0);
                    let _ = flyer.style().set_property("clip-path", &wait.1);
                    if let Some(seen) = seen.filter(|_| flyer.style().get_property_value("display").ok().as_deref() == Some("block")) {
                        spawn_local(async move {
                            motion::animate(&flyer, &[&[("transform", &seen)], &[("transform", &wait.0)]], motion::FADE_UP_MS, motion::EASE_OUT).await;
                        });
                    }
                }
                for selector in [".launch-shade", ".launch-black"] {
                    let Some(el) = stage_el(selector) else { continue };
                    let seen = motion::computed(&el, "opacity").unwrap_or_else(|| "0".into());
                    motion::cancel_all(&el);
                    spawn_local(async move {
                        if motion::animate(&el, &[&[("opacity", &seen)], &[("opacity", "0")]], motion::FADE_UP_MS, "ease").await {
                            motion::cancel_all(&el);
                        }
                    });
                }
                let text = error_note(&msg);
                self.note.set(Some(if game { note_beside(flight.wait, &text) } else { note_under(flight.wait, &text, true) }));
            }
        }
    }

    /// The picture lifts from where it is to the middle, as the page or home fades.
    async fn lift(self, run: u32) {
        let Some(flight) = self.flight.get_value() else { return };
        let (Some(flyer), Some(img)) = (stage_el(".launch-flyer"), stage_el(".launch-flyer img")) else {
            return;
        };
        if let Some(src) = &flight.picture {
            motion::decoded(src).await;
            if self.run.get_value() != run {
                return;
            }
            let _ = img.set_attribute("src", src);
        }
        let radius = RADIUS_REM * motion::viewport().0 / 192.0;
        // With nowhere to fly from, the picture fades in where it will wait.
        let full = motion::level() == Level::Full && !flight.appear;
        // A game's poster waits for the lights to go down, then glides to the spotlight.
        let game = self.kind() == Kind::Game;
        let (ms, delay, easing) =
            if game { (SPOT_MS, motion::LIGHTS_MS, motion::EASE_INOUT) } else { (motion::LIFT_MS, 0, motion::EASE_OUT) };
        let rest = flight
            .pose
            .clone()
            .unwrap_or_else(|| motion::pose(flight.start, flight.start, radius, 1.0));
        let wait = motion::pose(flight.start, flight.wait, radius, 1.0);
        // A launch abandoned a moment ago may still be fading its flyer out, or
        // have left the shade dark: start clean.
        reset_stage();
        let style = flyer.style();
        for (prop, value) in [
            ("left", format!("{}px", flight.start.left)),
            ("top", format!("{}px", flight.start.top)),
            ("width", format!("{}px", flight.start.width)),
            ("height", format!("{}px", flight.start.height)),
            ("transform", if full { rest.0.clone() } else { wait.0.clone() }),
            ("clip-path", if full { rest.1.clone() } else { wait.1.clone() }),
            ("opacity", "1".to_string()),
            ("display", "block".to_string()),
        ] {
            let _ = style.set_property(prop, &value);
        }
        // The flyer now carries the picture; what it came from goes.
        if let Some(source) = &flight.hide {
            let _ = source.style().set_property("visibility", "hidden");
        }
        let from_page = self.details.with_untracked(|d| d.is_some());
        if game {
            // Lights down: everything but the poster goes, to black.
            if from_page {
                details_page::fade_for_launch(motion::LIGHTS_MS);
            }
            if let Some(dark) = stage_el(".launch-dark") {
                spawn_local(async move {
                    motion::animate(&dark, &[&[("opacity", "0")], &[("opacity", "1")]], motion::LIGHTS_MS, "ease").await;
                });
            }
        } else if from_page {
            details_page::fade_for_launch(PAGE_OUT_MS);
        } else {
            for layer in home_layers() {
                let seen = motion::computed(&layer, "opacity").unwrap_or_else(|| "1".into());
                motion::cancel_all(&layer);
                spawn_local(async move {
                    motion::animate(&layer, &[&[("opacity", &seen)], &[("opacity", "0")]], motion::LIFT_MS, "ease").await;
                });
            }
        }
        let done = if full {
            motion::animate_after(
                &flyer,
                &[&[("transform", &rest.0), ("clip-path", &rest.1)], &[("transform", &wait.0), ("clip-path", &wait.1)]],
                ms,
                delay,
                easing,
            )
            .await
        } else {
            motion::animate_after(&flyer, &[&[("opacity", "0")], &[("opacity", "1")]], ms, delay, "ease").await
        };
        if !done || self.run.get_value() != run {
            return;
        }
        // Settle at the waiting spot, so the rush starts from a clean style.
        let _ = style.set_property("transform", &wait.0);
        let _ = style.set_property("clip-path", &wait.1);
        motion::cancel_all(&flyer);
        self.send(Event::LiftDone);
    }

    /// Into the picture: it grows past every edge and a shade over it darkens it
    /// as the black comes up. Transform and opacity only.
    async fn rush(self, run: u32) {
        let Some(flight) = self.flight.get_value() else { return };
        let (Some(flyer), Some(shade), Some(black)) =
            (stage_el(".launch-flyer"), stage_el(".launch-shade"), stage_el(".launch-black"))
        else {
            return;
        };
        if motion::level() == Level::Full {
            let radius = RADIUS_REM * motion::viewport().0 / 192.0;
            let (width, height) = motion::viewport();
            let zoom = motion::rush_zoom(flight.wait, width, height);
            let (t0, _) = motion::pose(flight.start, flight.wait, radius, 1.0);
            let (t1, _) = motion::pose(flight.start, flight.wait, radius, zoom);
            spawn_local(async move {
                motion::animate(&flyer, &[&[("transform", &t0)], &[("transform", &t1)]], motion::RUSH_MS, motion::EASE_IN).await;
            });
            spawn_local(async move {
                motion::animate(&shade, &[&[("opacity", "0")], &[("opacity", "1")]], motion::RUSH_MS, motion::EASE_IN).await;
            });
        }
        let easing = if motion::level() == Level::Full { motion::EASE_IN } else { "ease" };
        let done = motion::animate(&black, &[&[("opacity", "0")], &[("opacity", "1")]], motion::RUSH_MS, easing).await;
        if done && self.run.get_value() == run {
            self.send(Event::CommitDone);
        }
    }

    /// Put back what the flyer took its picture from.
    fn show_source(&self) {
        if let Some(source) = self.flight.get_value().and_then(|f| f.hide) {
            let _ = source.style().remove_property("visibility");
        }
    }
}

/// What a failed launch says: why, and the way out.
pub fn error_note(why: &str) -> String {
    const HINT: &str = "Press Back to go home.";
    let why = why.trim();
    if why.ends_with(HINT) {
        why.to_string()
    } else if why.ends_with(['.', '!', '?']) {
        format!("{why} {HINT}")
    } else {
        format!("{why}. {HINT}")
    }
}

/// Cancel everything left on the stage and put its inline styles back.
fn reset_stage() {
    for part in [".launch-dark", ".launch-flyer", ".launch-flyer img", ".launch-shade", ".launch-black"] {
        if let Some(el) = stage_el(part) {
            motion::cancel_all(&el);
        }
    }
    if let Some(flyer) = stage_el(".launch-flyer") {
        let _ = flyer.style().set_property("opacity", "1");
    }
}

fn note_under(at: Rect, text: &str, error: bool) -> Note {
    let rem = motion::viewport().0 / 192.0;
    Note { text: text.to_string(), error, top: at.top + at.height + 2.6 * rem, centre: at.left + at.width / 2.0, beside: false }
}

/// Why a game couldn't go in, where its steps were beside the spotlight.
fn note_beside(at: Rect, text: &str) -> Note {
    let rem = motion::viewport().0 / 192.0;
    Note { text: text.to_string(), error: true, top: at.top + 2.0 * rem, centre: at.left + at.width + 6.0 * rem, beside: true }
}

fn hide_flyer() {
    if let Some(flyer) = stage_el(".launch-flyer") {
        motion::cancel_all(&flyer);
        let _ = flyer.style().set_property("display", "none");
    }
    for part in [".launch-flyer img", ".launch-shade"] {
        if let Some(el) = stage_el(part) {
            motion::cancel_all(&el);
        }
    }
}

/// The layers a launch draws on, above everything else including the held player.
#[component]
pub fn LaunchStage(launcher: Launcher) -> impl IntoView {
    view! {
        <div class="launch-stage" data-testid="launch-stage">
            <div class="launch-dark"></div>
            <div class="launch-flyer"><img alt="" /><div class="launch-shade"></div></div>
            {move || launcher.note.get().map(|n| view! {
                <p class="launch-note" class:error=n.error class:beside=n.beside
                    style=format!("top:{}px;left:{}px", n.top, n.centre)>
                    {n.text}
                </p>
            })}
            <div class="launch-black"></div>
        </div>
    }
}
