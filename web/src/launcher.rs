//! Runs the launch transitions: steps the state machine (see `transition`) and
//! carries out what it asks for, in order, on the stage above everything.
//!
//! The stage is a flyer (the picture being launched), a line beneath it while
//! waiting, and a black that the rush ends on. Films for now.

use crate::components::details_page::{self, PlayFrom};
use crate::model::Item;
use crate::motion::{self, Level, Rect};
use crate::transition::{timeout_ms, Effect, Event, Kind, Phase, Transition};
use leptos::*;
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
    /// Its top edge and horizontal centre, in px.
    pub top: f64,
    pub centre: f64,
}

#[derive(Clone)]
struct Film {
    url: String,
    from_start: bool,
    picture: Option<String>,
    /// Where the flyer sets off from, and the box it's laid out in.
    start: Rect,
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
    details: RwSignal<Option<(Item, Option<Rect>)>>,
    pub note: RwSignal<Option<Note>>,
    film: StoredValue<Option<Film>>,
    /// Bumped per launch and on abandoning one, so a motion finishing late for
    /// an abandoned launch can't step the next.
    run: StoredValue<u32>,
    timer: StoredValue<u32>,
}

impl Launcher {
    pub fn new(playing: RwSignal<Option<String>>, details: RwSignal<Option<(Item, Option<Rect>)>>) -> Self {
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
            film: store_value(None),
            run: store_value(0),
            timer: store_value(0),
        };
        // The film was closed: the launch is over.
        create_effect(move |_| {
            if playing.get().is_none() && phase.get_untracked() == Phase::Content {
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

    /// Go into `item` (a film or episode with a stream), its `picture` flying from
    /// `start`, where it is on screen now.
    pub fn play_film(&self, item: &Item, from: PlayFrom, picture: Option<String>, start: Rect) {
        if self.phase.get_untracked() != Phase::Idle {
            return;
        }
        let (width, height) = motion::viewport();
        let wait = motion::wait_spot(start.width / start.height.max(1.0), width, height);
        self.film.set_value(Some(Film {
            url: item.action.value.clone(),
            from_start: from == PlayFrom::Start,
            picture,
            start,
            wait,
        }));
        self.run.update_value(|r| *r = r.wrapping_add(1));
        self.send(Event::Pressed(Kind::Film));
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
                let Some(film) = self.film.get_value() else { return };
                self.held.set(true);
                self.from_start.set(film.from_start);
                self.playing.set(Some(film.url));
            }
            Effect::StartLift => spawn_local(async move { this.lift(run).await }),
            Effect::ShowWaiting => {
                let Some(film) = self.film.get_value() else { return };
                self.note.set(Some(note_under(film.wait, "Starting", false)));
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
                spawn_local(async move { this.rush(run).await });
            }
            Effect::RevealContent => {
                // Under the black: the page and the flyer go, home comes back
                // behind the player, and the film starts.
                self.held.set(false);
                self.details.set(None);
                for layer in home_layers() {
                    motion::cancel_all(&layer);
                }
                hide_flyer();
                if let Some(black) = stage_el(".launch-black") {
                    spawn_local(async move {
                        if motion::animate(&black, &[&[("opacity", "1")], &[("opacity", "0")]], motion::FADE_UP_MS, "ease-out").await {
                            motion::cancel_all(&black);
                        }
                    });
                }
            }
            Effect::AbortLoad => {
                self.playing.set(None);
                self.held.set(false);
                self.from_start.set(false);
            }
            Effect::ReturnHome => {
                self.run.update_value(|r| *r = r.wrapping_add(1));
                // After a timeout nothing aborted the load.
                if self.held.get_untracked() {
                    self.playing.set(None);
                    self.held.set(false);
                }
                self.from_start.set(false);
                self.note.set(None);
                hide_flyer();
                if let Some(black) = stage_el(".launch-black") {
                    motion::cancel_all(&black);
                }
                self.details.set(None);
                for layer in home_layers() {
                    let seen = motion::computed(&layer, "opacity").unwrap_or_else(|| "0".into());
                    motion::cancel_all(&layer);
                    spawn_local(async move {
                        if motion::animate(&layer, &[&[("opacity", &seen)], &[("opacity", "1")]], HOME_IN_MS, "ease").await {
                            motion::cancel_all(&layer);
                        }
                    });
                }
            }
            Effect::ShowError(msg) => {
                let Some(film) = self.film.get_value() else { return };
                self.note.set(Some(note_under(film.wait, &msg, true)));
            }
        }
    }

    /// The picture lifts from where it is to the middle, as the page or home fades.
    async fn lift(self, run: u32) {
        let Some(film) = self.film.get_value() else { return };
        let (Some(flyer), Some(img)) = (stage_el(".launch-flyer"), stage_el(".launch-flyer img")) else {
            return;
        };
        if let Some(src) = &film.picture {
            motion::decoded(src).await;
            if self.run.get_value() != run {
                return;
            }
            let _ = img.set_attribute("src", src);
        }
        let radius = RADIUS_REM * motion::viewport().0 / 192.0;
        let full = motion::level() == Level::Full;
        let rest = motion::pose(film.start, film.start, radius, 1.0);
        let wait = motion::pose(film.start, film.wait, radius, 1.0);
        let style = flyer.style();
        for (prop, value) in [
            ("left", format!("{}px", film.start.left)),
            ("top", format!("{}px", film.start.top)),
            ("width", format!("{}px", film.start.width)),
            ("height", format!("{}px", film.start.height)),
            ("transform", if full { rest.0.clone() } else { wait.0.clone() }),
            ("clip-path", if full { rest.1.clone() } else { wait.1.clone() }),
            ("display", "block".to_string()),
        ] {
            let _ = style.set_property(prop, &value);
        }
        // The flyer now carries the picture; what it came from goes.
        let from_page = self.details.with_untracked(|d| d.is_some());
        if from_page {
            details_page::fade_for_launch(PAGE_OUT_MS);
        } else {
            for layer in home_layers() {
                spawn_local(async move {
                    motion::animate(&layer, &[&[("opacity", "1")], &[("opacity", "0")]], motion::LIFT_MS, "ease").await;
                });
            }
        }
        let done = if full {
            motion::animate(
                &flyer,
                &[&[("transform", &rest.0), ("clip-path", &rest.1)], &[("transform", &wait.0), ("clip-path", &wait.1)]],
                motion::LIFT_MS,
                motion::EASE_OUT,
            )
            .await
        } else {
            motion::animate(&flyer, &[&[("opacity", "0")], &[("opacity", "1")]], motion::LIFT_MS, "ease").await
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

    /// Into the picture: it grows past every edge and darkens as the black comes up.
    async fn rush(self, run: u32) {
        let Some(film) = self.film.get_value() else { return };
        let (Some(flyer), Some(black)) = (stage_el(".launch-flyer"), stage_el(".launch-black")) else {
            return;
        };
        if motion::level() == Level::Full {
            let radius = RADIUS_REM * motion::viewport().0 / 192.0;
            let (width, height) = motion::viewport();
            let zoom = motion::rush_zoom(film.wait, width, height);
            let (t0, _) = motion::pose(film.start, film.wait, radius, 1.0);
            let (t1, _) = motion::pose(film.start, film.wait, radius, zoom);
            spawn_local(async move {
                motion::animate(
                    &flyer,
                    &[&[("transform", &t0), ("filter", "brightness(1)")], &[("transform", &t1), ("filter", "brightness(0)")]],
                    motion::RUSH_MS,
                    motion::EASE_IN,
                )
                .await;
            });
        }
        let easing = if motion::level() == Level::Full { motion::EASE_IN } else { "ease" };
        let done = motion::animate(&black, &[&[("opacity", "0")], &[("opacity", "1")]], motion::RUSH_MS, easing).await;
        if done && self.run.get_value() == run {
            self.send(Event::CommitDone);
        }
    }
}

fn note_under(at: Rect, text: &str, error: bool) -> Note {
    let rem = motion::viewport().0 / 192.0;
    Note { text: text.to_string(), error, top: at.top + at.height + 2.6 * rem, centre: at.left + at.width / 2.0 }
}

fn hide_flyer() {
    if let Some(flyer) = stage_el(".launch-flyer") {
        motion::cancel_all(&flyer);
        let _ = flyer.style().set_property("display", "none");
    }
    if let Some(img) = stage_el(".launch-flyer img") {
        motion::cancel_all(&img);
    }
}

/// The layers a launch draws on, above everything else including the held player.
#[component]
pub fn LaunchStage(launcher: Launcher) -> impl IntoView {
    view! {
        <div class="launch-stage" data-testid="launch-stage">
            <div class="launch-flyer"><img alt="" /></div>
            {move || launcher.note.get().map(|n| view! {
                <p class="launch-note" class:error=n.error
                    style=format!("top:{}px;left:{}px", n.top, n.centre)>
                    {n.text}
                </p>
            })}
            <div class="launch-black"></div>
        </div>
    }
}
