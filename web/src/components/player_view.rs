use crate::api::{negotiate_play, AudioTrack, SubtitleTrack};
use crate::components::player_capsule::PlayerCapsule;
use crate::components::subtitle_layer::SubtitleLayer;
use crate::components::track_panel::{audio_switchable, subtitle_label, TrackPanel};
use crate::config::resolve_image_url;
use crate::player::{
    apply_text_modes, attach_source, detect_audio_codecs, detect_video_codecs,
    is_negotiation_url, negotiation_request_url, AttachHandle,
};
use crate::dom_nav;
use crate::i18n::t;
use crate::nav::Direction;
use crate::player_fmt::{cue_lines, format_seek_delta, now_minutes_of_day, CueSpan};
use crate::player_keys::{player_key, seek_target, start_gap_skip, ChromeLayer, PlayerKey, BAR_SELECTOR, AUDIO_COLUMN, CONTROLS_SCOPE, PANEL_SCOPE, SUBS_COLUMN};
use crate::reporter::{resume_seconds, send_report, spawn_progress_loop, ReportContext};
use leptos::*;
use leptos::html::Video;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{HtmlVideoElement, TextTrack};

/// A `cuechange` listener on the selected text track. Dropping it (or calling
/// `unbind`) removes the listener, so a track change never leaves a stale one.
struct CueBinding {
    track: TextTrack,
    listener: Closure<dyn FnMut()>,
}

impl CueBinding {
    fn unbind(self) {
        let _ = self
            .track
            .remove_event_listener_with_callback("cuechange", self.listener.as_ref().unchecked_ref());
    }
}

/// The text of a track's active cues, one cue after another, as cleaned lines.
pub fn active_cue_lines(track: &TextTrack) -> Vec<Vec<CueSpan>> {
    track.active_cues().map(|c| cue_list_lines(&c)).unwrap_or_default()
}

/// Cue texts of a cue list, joined by newlines and cleaned into lines.
pub fn cue_list_lines(cues: &web_sys::TextTrackCueList) -> Vec<Vec<CueSpan>> {
    let texts: Vec<String> = (0..cues.length())
        .filter_map(|i| cues.get(i))
        .filter_map(|c| c.dyn_into::<web_sys::VttCue>().ok())
        .map(|c| c.text())
        .collect();
    cue_lines(&texts.join("\n"))
}

/// Player lifecycle surfaced to the user: spinner while negotiating or
/// buffering, a message instead of a silent black screen on failure.
#[derive(Clone, PartialEq)]
enum PlayerStatus {
    Loading,
    Ready,
    Error(String),
    /// The <video> element itself failed; the text is translated on display.
    StreamFailed,
}

/// Where playback begins: an explicit override (the position carried across
/// a mid-film re-negotiation) beats the saved resume point; `from_start`
/// discards only the saved point, or an audio switch would rewind the film.
pub fn start_position(
    resume: Option<f64>,
    resume_override: Option<f64>,
    from_start: bool,
) -> Option<f64> {
    let resume = if from_start { None } else { resume };
    resume_override.or(resume)
}

/// How long the player waits without input before its buttons and the
/// pointer get out of the film.
pub const CHROME_IDLE_MS: u32 = 3_000;

/// How long the slim seek strip stays after the last seek from a clean screen.
pub const SEEK_STRIP_MS: u32 = 2_000;

/// The capsule's fade-out (`.player-idle .player-capsule` in app.scss), which
/// the strip's slim layout outlasts.
const STRIP_FADE_MS: u32 = 450;

/// A fresh number for each opening of the track panel, shared by all players:
/// `dom_nav` remembers its position per key, and a reused key would bring back
/// the last film's choice.
fn next_panel_gen() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static GEN: AtomicU32 = AtomicU32::new(0);
    GEN.fetch_add(1, Ordering::Relaxed) + 1
}

/// The end of the buffered range the playhead is in (the playhead itself
/// when nothing around it is loaded).
fn buffered_ranges(el: &HtmlVideoElement) -> Vec<(f64, f64)> {
    let ranges = el.buffered();
    (0..ranges.length())
        .filter_map(|i| Some((ranges.start(i).ok()?, ranges.end(i).ok()?)))
        .collect()
}

/// Until the video has a frame at its playhead, check whether the playhead sits
/// just before the loaded data and move it there (see `start_gap_skip`). Polled,
/// as MSE appends need not fire `progress`; gives up after `START_GAP_WATCH_MS`.
fn watch_start_gap(video: HtmlVideoElement, alive: Rc<Cell<bool>>) {
    const STEP_MS: u32 = 250;
    const START_GAP_WATCH_MS: u32 = 30_000;
    spawn_local(async move {
        for _ in 0..START_GAP_WATCH_MS / STEP_MS {
            gloo_timers::future::TimeoutFuture::new(STEP_MS).await;
            // HAVE_CURRENT_DATA: there is a frame at the playhead.
            if !alive.get() || video.ready_state() >= 2 {
                return;
            }
            if let Some(to) = start_gap_skip(video.current_time(), &buffered_ranges(&video)) {
                logging::log!("player: playhead {:.3} before loaded data, moving to {to:.3}", video.current_time());
                video.set_current_time(to);
                return;
            }
        }
    });
}

fn buffered_end(el: &HtmlVideoElement) -> f64 {
    let at = el.current_time();
    buffered_ranges(el)
        .into_iter()
        .find(|(start, end)| *start <= at + 0.5 && at <= *end)
        .map(|(_, end)| end)
        .unwrap_or(at)
}

/// Whether the player's own buttons and the pointer are hidden. Only while
/// the film is actually playing and nobody has touched anything for
/// `CHROME_IDLE_MS`: paused, an open track panel, the spinner and an error all
/// keep them up. The capsule fades on the same cue.
/// `dismissed`: Back hid them, which holds until the next input, paused or not.
pub fn chrome_hidden(playing: bool, idle: bool, menu_open: bool, busy: bool, dismissed: bool) -> bool {
    (dismissed || (playing && idle)) && !menu_open && !busy
}

/// Whether the capsule's progress bar has focus.
fn bar_has_focus() -> bool {
    gloo_utils::document()
        .active_element()
        .is_some_and(|el| el.matches(BAR_SELECTOR).unwrap_or(false))
}

#[component]
pub fn PlayerView(
    url: String,
    base: String,
    on_close: Callback<()>,
    /// Bumped by the app when a play/pause key arrives. A counter rather than
    /// a bool because the meaningful event is "the user pressed it again",
    /// which a toggle flag cannot express when the video is paused by other
    /// means (buffering, the native controls, losing the stream).
    play_pause: RwSignal<u32>,
    /// While true the film loads to its start position without playing or
    /// showing; dropping to false starts it.
    #[prop(optional)]
    held: Option<Signal<bool>>,
    /// Fires once, on the first `canplay` after the start position is
    /// applied, so a held player can tell its owner it is ready to start.
    #[prop(optional)]
    on_ready: Option<Callback<()>>,
    /// Ignore the saved resume point and start at 0.
    #[prop(optional)]
    from_start: bool,
    /// Told what went wrong whenever the player shows an error, so an owner
    /// waiting on a held player needn't wait for its own timeout.
    #[prop(optional)]
    on_error: Option<Callback<String>>,
    /// Remote keys while the film is up, numbered so the same key twice is
    /// two presses (see `player_keys`). Play/pause and Home go elsewhere.
    #[prop(optional)]
    keys: Option<RwSignal<(u32, Direction)>>,
    /// The film's frame rate, as negotiation learns it; before `on_ready`.
    #[prop(optional)]
    on_frame_rate: Option<Callback<Option<f64>>>,
    /// The film has played to its end.
    #[prop(optional)]
    on_ended: Option<Callback<()>>,
    /// The playing item's title, for the capsule's top line.
    #[prop(optional, into)]
    title: Signal<Option<String>>,
    /// The item's second line (an episode's "S1 E2 · …"), after the title.
    #[prop(optional, into)]
    subtitle: Signal<Option<String>>,
    /// Something sits over the film (search, opened by voice): it pauses
    /// while covered, and plays again when uncovered only if covering is
    /// what paused it.
    #[prop(optional, into)]
    covered: Signal<bool>,
) -> impl IntoView {
    let video_ref: NodeRef<Video> = create_node_ref();
    let attach_handle: Rc<RefCell<Option<AttachHandle>>> = Rc::new(RefCell::new(None));
    let report_ctx: Rc<RefCell<Option<Rc<ReportContext>>>> = Rc::new(RefCell::new(None));
    let resume_to: Rc<Cell<Option<f64>>> = Rc::new(Cell::new(None));
    let alive = Rc::new(Cell::new(true));
    // Per-session liveness for the progress loop: re-negotiation must stop
    // the old session's loop (alive covers only component teardown), or it
    // keeps reporting a dead play_session_id alongside the new one.
    let session_alive: Rc<RefCell<Rc<Cell<bool>>>> =
        Rc::new(RefCell::new(Rc::new(Cell::new(true))));
    let started_sent = Rc::new(Cell::new(false));
    // Read continuously so the final "stopped" report has a position even if
    // the <video> node is already gone during cleanup.
    let last_position = Rc::new(Cell::new(0.0_f64));

    let status = create_rw_signal(PlayerStatus::Loading);
    // Whether the film is running, from the video's own events.
    let playing = create_rw_signal(false);
    // Set by the first `playing`: until then the load is not something the
    // capsule has to stay up for (a held start must not flash it).
    let started = create_rw_signal(false);
    // Between a session restart (audio switch, burn-in) and its `playing`: the
    // new source reports 0:00 and no length before it reaches the old spot,
    // and the capsule must not jump back to the start meanwhile.
    let restarting = Rc::new(Cell::new(false));
    // Whether a hold was dropped: the film is starting on its owner's cue.
    let released = create_rw_signal(false);
    // Auto-hide. `idle` turns on CHROME_IDLE_MS after the last pointer move
    // or key (see `wake` below), so a remote switched from air mouse to d-pad
    // mid-film no longer leaves the pointer and capsule on top of it.
    let idle = create_rw_signal(false);
    // Back hid the bar: it stays hidden, paused or not, until the next input.
    let dismissed = create_rw_signal(false);
    // The slim seek strip, after a seek from a clean screen: where the run of
    // seeks started and how far it has moved the film.
    let strip = create_rw_signal(false);
    // The strip's slim layout, held for its fade-out after `strip` ends so the
    // full bar never flashes on the way out.
    let strip_layout = create_rw_signal(false);
    let strip_layout_timer: Rc<RefCell<Option<leptos::leptos_dom::helpers::TimeoutHandle>>> =
        Rc::new(RefCell::new(None));
    let strip_origin = store_value(0.0_f64);
    let seek_delta = create_rw_signal(0.0_f64);
    let strip_timer: Rc<RefCell<Option<leptos::leptos_dom::helpers::TimeoutHandle>>> =
        Rc::new(RefCell::new(None));
    let idle_timer: Rc<RefCell<Option<leptos::leptos_dom::helpers::TimeoutHandle>>> =
        Rc::new(RefCell::new(None));
    // What the capsule shows, from the video's own events (a seek key moves
    // `position` at once, before `seeked`).
    let position = create_rw_signal(0.0_f64);
    let duration = create_rw_signal(f64::NAN);
    let buffered = create_rw_signal(0.0_f64);
    let paused = create_rw_signal(true);
    let subtitles = create_rw_signal(Vec::<SubtitleTrack>::new());
    // Selected subtitle stream index (None = off). Text tracks toggle
    // locally; a bitmap index means the server is burning it in.
    let active_sub = create_rw_signal(None::<i64>);
    // Subtitles are drawn by SubtitleLayer from the selected (Hidden) track's
    // active cues; the binding keeps that track's cuechange listener so it is
    // replaced when the track changes and removed on cleanup.
    let cue_text = create_rw_signal(Vec::<Vec<CueSpan>>::new());
    let cue_binding: Rc<RefCell<Option<CueBinding>>> = Rc::new(RefCell::new(None));
    let select_text: Rc<dyn Fn(&HtmlVideoElement, Option<i64>)> = {
        let cue_binding = cue_binding.clone();
        Rc::new(move |el, sel| {
            let track = apply_text_modes(el, sel);
            if let Some(old) = cue_binding.borrow_mut().take() {
                old.unbind();
            }
            cue_text.set(Vec::new());
            if let Some(track) = track {
                let reader = track.clone();
                let listener = Closure::<dyn FnMut()>::new(move || {
                    cue_text.set(active_cue_lines(&reader));
                });
                let _ = track.add_event_listener_with_callback(
                    "cuechange",
                    listener.as_ref().unchecked_ref(),
                );
                cue_text.set(active_cue_lines(&track));
                *cue_binding.borrow_mut() = Some(CueBinding { track, listener });
            }
        })
    };
    // The combined "Ljud & text" panel. `panel_gen` is unique per opening (across
    // films too) so each one lands on the active choice, not a stale remembered position.
    let panel_open = create_rw_signal(false);
    let panel_gen = create_rw_signal(0u32);
    let panel_key = move || format!("player-panel-{}", panel_gen.get_untracked());

    let audio_tracks = create_rw_signal(Vec::<AudioTrack>::new());
    // What the server picked for the current session vs. what the user chose.
    // Only an explicit user choice is sent back on re-negotiation — echoing
    // the server default would needlessly force direct play off.
    let default_audio = create_rw_signal(None::<i64>);
    let chosen_audio = create_rw_signal(None::<i64>);

    // Negotiate against the backend and attach the resulting stream.
    // `burn_in` opts into server-side encoding of a bitmap subtitle;
    // `audio` selects a non-default audio track; `source_id` pins the
    // session's media source (Jellyfin ignores an audio index without it);
    // `resume_override` carries the pre-switch position across a
    // re-negotiation (otherwise the session's saved resume point is used).
    let negotiate_and_attach: Rc<dyn Fn(Option<i64>, Option<i64>, Option<String>, Option<f64>)> = {
        let base = base.clone();
        let url = url.clone();
        let attach_handle = attach_handle.clone();
        let report_ctx = report_ctx.clone();
        let resume_to = resume_to.clone();
        let alive = alive.clone();
        Rc::new(move |burn_in, audio, source_id: Option<String>, resume_override| {
            let Some(el) = video_ref.get_untracked() else {
                return;
            };
            let video: HtmlVideoElement = (*el).clone();
            let request = negotiation_request_url(
                &base,
                &url,
                &detect_video_codecs(),
                &detect_audio_codecs(),
                burn_in,
                audio,
                source_id.as_deref(),
            );
            let base = base.clone();
            let attach_handle = attach_handle.clone();
            let report_ctx = report_ctx.clone();
            let resume_to = resume_to.clone();
            let alive = alive.clone();
            spawn_local(async move {
                match negotiate_play(&request).await {
                    Ok(res) => {
                        if !alive.get() {
                            return;
                        }
                        let start_at = start_position(
                            res.session.as_ref().and_then(|s| resume_seconds(s.resume_ticks)),
                            resume_override,
                            from_start,
                        );
                        // hls.js starts at start_at via config; the
                        // loadedmetadata seek (via resume_to) covers
                        // direct/native playback.
                        resume_to.set(start_at);
                        if let Some(sess) = res.session {
                            report_ctx.replace(Some(Rc::new(ReportContext {
                                report_url: resolve_image_url(&base, &sess.report_url),
                                play_session_id: sess.play_session_id,
                                media_source_id: sess.media_source_id,
                                play_method: res.play_method.clone(),
                                runtime_ticks: sess.runtime_ticks.unwrap_or(0),
                                from_tv: crate::bridge::is_tv(),
                            })));
                        }
                        if let Some(cb) = on_frame_rate {
                            cb.call(res.frame_rate);
                        }
                        subtitles.set(res.subtitles);
                        audio_tracks.set(res.audio_tracks);
                        default_audio.set(res.audio_stream_index);
                        let resolved = resolve_image_url(&base, &res.url);
                        attach_handle.replace(Some(attach_source(&video, &resolved, start_at)));
                    }
                    Err(e) => {
                        logging::error!("playback negotiation failed: {e}");
                        if alive.get() {
                            status.set(PlayerStatus::Error(e));
                        }
                    }
                }
            });
        })
    };

    {
        let base = base.clone();
        let url = url.clone();
        let attach_handle = attach_handle.clone();
        let negotiate_and_attach = negotiate_and_attach.clone();
        create_effect(move |_| {
            if let Some(el) = video_ref.get() {
                if is_negotiation_url(&url) {
                    // /play action: ask the backend for a stream negotiated
                    // against this webview's decodable codecs, then attach.
                    negotiate_and_attach(None, None, None, None);
                } else {
                    // The backend emits relative /stream/... action URLs;
                    // resolve them against the backend base or the request
                    // goes to whatever host serves the UI.
                    let video: HtmlVideoElement = (*el).clone();
                    let resolved = resolve_image_url(&base, &url);
                    attach_handle.replace(Some(attach_source(&video, &resolved, None)));
                }
            }
        });
    }

    // Resume before any report can fire: loadedmetadata precedes `playing`,
    // so a saved position is never clobbered by a position-0 report. Track
    // modes are re-applied here too: after a re-negotiation the <track>
    // elements are freshly created and default to disabled.
    let on_loadedmetadata = {
        let resume_to = resume_to.clone();
        let select_text = select_text.clone();
        let alive = alive.clone();
        move |_| {
            if let Some(el) = video_ref.get_untracked() {
                if let Some(secs) = resume_to.take() {
                    el.set_current_time(secs);
                }
                watch_start_gap((*el).clone(), alive.clone());
                select_text(&el, active_sub.get_untracked());
            }
        }
    };

    // Held players announce readiness once. canplay follows loadedmetadata,
    // where the resume seek is made (hls.js got its startPosition at attach),
    // so the start position is already in effect by the time it fires.
    let ready_sent = Rc::new(Cell::new(false));
    let on_canplay = move |_| {
        if !ready_sent.replace(true) {
            if let Some(cb) = on_ready {
                cb.call(());
            }
        }
    };

    // Releasing the hold starts the film; autoplay was off while held.
    // Seeded from the mount-time value: effects run after mount, so a hold
    // dropped before the first run must still count as a release.
    let was_held = held.map(|h| h.get_untracked()).unwrap_or(false);
    let release_timer = idle_timer.clone();
    create_effect(move |prev: Option<bool>| {
        let is_held = held.map(|h| h.get()).unwrap_or(false);
        let was = prev.unwrap_or(was_held);
        if was && !is_held {
            // A released film starts clean: no capsule over its first frames
            // (nobody touched anything), only a key or the pointer brings it up.
            released.set(true);
            idle.set(true);
            if let Some(old) = release_timer.borrow_mut().take() {
                old.clear();
            }
        }
        if let Some(video) = video_ref.get_untracked() {
            if was && !is_held {
                let _ = video.play();
            } else if !was && is_held {
                // Held again, as a film leaving under the black is.
                let _ = video.pause();
            }
        }
        is_held
    });

    // Covered (search over the film, by voice): pause, and on uncovering play
    // only if covering is what paused it.
    let covered_paused = Rc::new(Cell::new(false));
    create_effect(move |prev: Option<bool>| {
        let now = covered.get();
        if prev.is_some_and(|was| was != now) {
            if let Some(video) = video_ref.get_untracked() {
                if now {
                    covered_paused.set(!video.paused());
                    if !video.paused() {
                        let _ = video.pause();
                    }
                } else if covered_paused.replace(false) {
                    let _ = video.play();
                }
            }
        }
        now
    });

    // First `playing` event: session is live — report started, start the loop.
    let on_playing = {
        let report_ctx = report_ctx.clone();
        let started_sent = started_sent.clone();
        let session_alive = session_alive.clone();
        let base = base.clone();
        let restarting = restarting.clone();
        move |_| {
            restarting.set(false);
            status.set(PlayerStatus::Ready);
            playing.set(true);
            started.set(true);
            if started_sent.get() {
                return;
            }
            let ctx = report_ctx.borrow().clone();
            if let (Some(ctx), Some(el)) = (ctx, video_ref.get_untracked()) {
                started_sent.set(true);
                let video: HtmlVideoElement = (*el).clone();
                let position = video.current_time();
                {
                    let ctx = ctx.clone();
                    spawn_local(async move {
                        send_report(&ctx, "started", position, false).await;
                    });
                }
                crate::player::spawn_stats_loop(base.clone(), video.clone(), session_alive.borrow().clone());
                spawn_progress_loop(ctx, video, session_alive.borrow().clone());
            }
        }
    };

    if let Some(report) = on_error {
        create_effect(move |_| {
            match status.get() {
                PlayerStatus::Error(detail) => report.call(detail),
                PlayerStatus::StreamFailed => report.call(t::player_stream_failed()),
                _ => {}
            }
        });
    }

    // Stall mid-playback: bring the spinner back (never over an error).
    let on_waiting = move |_| {
        if status.get_untracked() == PlayerStatus::Ready {
            status.set(PlayerStatus::Loading);
        }
    };

    // <video> element error (bad stream, network death): surface it. The
    // alive guard skips events triggered by our own teardown.
    let on_video_error = {
        let alive = alive.clone();
        move |_| {
            if alive.get() {
                status.set(PlayerStatus::StreamFailed);
            }
        }
    };

    // Immediate progress on pause/unpause/seek so state changes land now,
    // not up to 10s later.
    let progress_now: Rc<dyn Fn()> = {
        let report_ctx = report_ctx.clone();
        let started_sent = started_sent.clone();
        Rc::new(move || {
            if !started_sent.get() {
                return;
            }
            let ctx = report_ctx.borrow().clone();
            if let (Some(ctx), Some(el)) = (ctx, video_ref.get_untracked()) {
                let position = el.current_time();
                let paused = el.paused();
                spawn_local(async move {
                    send_report(&ctx, "progress", position, paused).await;
                });
            }
        })
    };

    let on_timeupdate = {
        let last_position = last_position.clone();
        let restarting = restarting.clone();
        move |_| {
            if let Some(el) = video_ref.get_untracked() {
                let t = el.current_time();
                if t.is_finite() && t > 0.0 {
                    last_position.set(t);
                }
                // A restarting source starts out at 0 before it reaches the
                // old spot; the capsule keeps showing where the film was.
                if t.is_finite() && !(restarting.get() && t <= 0.0) {
                    position.set(t);
                }
            }
        }
    };
    // Unknown (NaN) or a live stream (Infinity) both come through as is; the
    // capsule then shows no remaining time and no end. A restarting source
    // has no length yet; the old one stands until it does.
    let on_durationchange = {
        let restarting = restarting.clone();
        move |_| {
            if let Some(el) = video_ref.get_untracked() {
                let length = el.duration();
                if !(restarting.get() && length.is_nan()) {
                    duration.set(length);
                }
            }
        }
    };
    // The end of the buffered range the playhead is in.
    let on_progress = move |_| {
        if let Some(el) = video_ref.get_untracked() {
            buffered.set(buffered_end(&el));
        }
    };

    // Track changes that only exist in a new server job (bitmap burn-in,
    // audio switch) need a new session: report the old one stopped (kills
    // its transcode job server-side), re-negotiate, resume where we were.
    let restart_session: Rc<dyn Fn(Option<i64>, Option<i64>)> = {
        let report_ctx = report_ctx.clone();
        let started_sent = started_sent.clone();
        let session_alive = session_alive.clone();
        let attach_handle = attach_handle.clone();
        let last_position = last_position.clone();
        let negotiate_and_attach = negotiate_and_attach.clone();
        let cue_binding = cue_binding.clone();
        let restarting = restarting.clone();
        Rc::new(move |burn_in, audio| {
            restarting.set(true);
            let position = last_position.get();
            // Pin the source we were playing: Jellyfin only honors an
            // explicit audio index when the request names the media source.
            let source_id = report_ctx
                .borrow()
                .as_ref()
                .map(|ctx| ctx.media_source_id.clone());
            if started_sent.get() {
                if let Some(ctx) = report_ctx.borrow().clone() {
                    spawn_local(async move {
                        send_report(&ctx, "stopped", position, true).await;
                    });
                }
            }
            // End the old session's progress loop; the new session gets a
            // fresh flag when its `playing` event starts a new loop.
            session_alive.borrow().set(false);
            *session_alive.borrow_mut() = Rc::new(Cell::new(true));
            started_sent.set(false);
            if let Some(handle) = attach_handle.borrow_mut().take() {
                let el = video_ref.get_untracked();
                handle.detach(el.as_deref());
            }
            // Unbind first so the old track cannot refill the layer.
            if let Some(old) = cue_binding.borrow_mut().take() {
                old.unbind();
            }
            cue_text.set(Vec::new());
            status.set(PlayerStatus::Loading);
            negotiate_and_attach(burn_in, audio, source_id, Some(position));
        })
    };

    // Subtitle choice from the menu. Text tracks flip locally; a change in
    // burn-in state (bitmap picked, or dropped) restarts the session.
    let on_sub_select = {
        let restart_session = restart_session.clone();
        let select_text = select_text.clone();
        Callback::new(move |sel: Option<i64>| {
            let subs = subtitles.get_untracked();
            let is_burn = |i: &i64| subs.iter().any(|t| t.index == *i && !t.is_text);
            let prev_burn = active_sub.get_untracked().filter(|i| is_burn(i));
            let new_burn = sel.filter(|i| is_burn(i));
            active_sub.set(sel);
            if let Some(el) = video_ref.get_untracked() {
                select_text(&el, sel);
            }
            if new_burn == prev_burn {
                return;
            }
            restart_session(new_burn, chosen_audio.get_untracked());
        })
    };

    // Audio choice from the menu: a different track only exists in a new
    // server job, so any change restarts the session at the same position.
    // The subtitle burn-in choice must survive the restart.
    let on_audio_select = {
        let restart_session = restart_session.clone();
        Callback::new(move |sel: i64| {
            let current = chosen_audio.get_untracked().or(default_audio.get_untracked());
            if current == Some(sel) {
                return;
            }
            chosen_audio.set(Some(sel));
            let subs = subtitles.get_untracked();
            let burn = active_sub
                .get_untracked()
                .filter(|i| subs.iter().any(|t| t.index == *i && !t.is_text));
            restart_session(burn, Some(sel));
        })
    };

    {
        let alive = alive.clone();
        let report_ctx = report_ctx.clone();
        let started_sent = started_sent.clone();
        let attach_handle = attach_handle.clone();
        let last_position = last_position.clone();
        let session_alive = session_alive.clone();
        let cue_binding = cue_binding.clone();
        on_cleanup(move || {
            alive.set(false);
            if let Some(b) = cue_binding.borrow_mut().take() {
                b.unbind();
            }
            session_alive.borrow().set(false);
            if started_sent.get() {
                if let Some(ctx) = report_ctx.borrow().clone() {
                    let position = last_position.get();
                    spawn_local(async move {
                        send_report(&ctx, "stopped", position, true).await;
                    });
                }
            }
            // Detach or hls.js keeps fetching segments — which would restart
            // the server transcode right after the stopped report killed it.
            if let Some(handle) = attach_handle.borrow_mut().take() {
                let el = video_ref.get_untracked();
                handle.detach(el.as_deref());
            }
        });
    }

    let on_pause = {
        let progress_now = progress_now.clone();
        move |_| {
            playing.set(false);
            paused.set(true);
            progress_now()
        }
    };
    let on_play = {
        let progress_now = progress_now.clone();
        move |_| {
            paused.set(false);
            progress_now()
        }
    };
    let on_seeked = move |_| {
        if let Some(el) = video_ref.get_untracked() {
            let t = el.current_time();
            if t.is_finite() {
                position.set(t);
            }
            buffered.set(buffered_end(&el));
        }
        progress_now()
    };

    // The pointer resting on the capsule holds it up; a remote key (cleared in
    // the `keys` effect, which every remote press reaches) means the pointer
    // is parked, not pointing, so it lets go.
    let hovering = create_rw_signal(false);
    let wake: Rc<dyn Fn()> = {
        let idle_timer = idle_timer.clone();
        Rc::new(move || {
            idle.set(false);
            if let Some(old) = idle_timer.borrow_mut().take() {
                old.clear();
            }
            if let Ok(handle) = leptos::leptos_dom::helpers::set_timeout_with_handle(
                move || idle.set(true),
                std::time::Duration::from_millis(CHROME_IDLE_MS as u64),
            ) {
                *idle_timer.borrow_mut() = Some(handle);
            }
        })
    };
    // A held film's countdown starts at its release (the effect above), not
    // at mount under the black.
    if was_held {
        idle.set(true);
    } else {
        wake();
    }
    // Same-position moves are the browser re-announcing a pointer nobody
    // touched; they must not keep the chrome up.
    let pointer_listener = {
        let wake = wake.clone();
        let last = store_value((i32::MIN, i32::MIN));
        window_event_listener(ev::mousemove, move |ev| {
            let at = (ev.client_x(), ev.client_y());
            if last.get_value() != at {
                last.set_value(at);
                dismissed.set(false);
                wake();
            }
        })
    };
    {
        let idle_timer = idle_timer.clone();
        on_cleanup(move || {
            pointer_listener.remove();
            if let Some(handle) = idle_timer.borrow_mut().take() {
                handle.clear();
            }
        });
    }
    // Transport keys go through the app's single input handler like
    // everything else, arriving here as a signal rather than as a second
    // keydown listener that would race the first.
    {
    let wake = wake.clone();
    create_effect(move |prev: Option<u32>| {
        let tick = play_pause.get();
        // Mounting is not a keypress, so the first run only records the value.
        if prev.is_some() && prev != Some(tick) {
            dismissed.set(false);
            wake();
            if let Some(video) = video_ref.get_untracked() {
                if video.paused() {
                    let _ = video.play();
                } else {
                    let _ = video.pause();
                }
            }
        }
        tick
    });
    }

    // Focus on the player's own buttons, from the remote: they must not
    // fade out from under it.
    let on_controls = create_rw_signal(false);
    let toggle_pause = move || {
        if let Some(video) = video_ref.get_untracked() {
            if video.paused() {
                let _ = video.play();
            } else {
                let _ = video.pause();
            }
        }
    };
    // The capsule moves with the press, not when the video gets round to `seeked`.
    let seek_to = move |to: f64| {
        if let Some(video) = video_ref.get_untracked() {
            video.set_current_time(to);
            position.set(to);
        }
    };
    // Opens the "Ljud & text" panel and puts focus in it, subtitles first when
    // there are any, else audio. Nothing to choose: no panel.
    let open_panel = move || {
        if audio_switchable(&audio_tracks.get_untracked()) || !subtitles.get_untracked().is_empty() {
            panel_gen.set(next_panel_gen());
            panel_open.set(true);
            dom_nav::after_render(move || {
                let column = if dom_nav::has_controls(SUBS_COLUMN) { SUBS_COLUMN } else { AUDIO_COLUMN };
                dom_nav::enter(column, &panel_key());
            });
        }
    };
    // Held, the scrim is invisible and the capsule counts as hidden. Released
    // and not yet started, the film is on its way: its load is no reason to
    // put the capsule up (only input is), so the start shows no flash of it.
    // The first load and an error keep the chrome up: nothing to hide then.
    // A stall mid-film does not: its spinner shows on its own, and the bar
    // keeps following the keys (a seek into unbuffered data still strips).
    let busy = move || {
        let starting = released.get() && !started.get();
        match status.get() {
            PlayerStatus::Ready => false,
            PlayerStatus::Loading => !started.get() && !starting,
            PlayerStatus::Error(_) | PlayerStatus::StreamFailed => true,
        }
    };
    let hide_chrome = move || {
        if held.map(|h| h.get()).unwrap_or(false) {
            return true;
        }
        let starting = released.get() && !started.get();
        chrome_hidden(
            playing.get() || starting,
            idle.get(),
            panel_open.get() || on_controls.get() || hovering.get(),
            busy(),
            dismissed.get(),
        )
    };
    // Whether the bar is up right now, read without subscribing (for the keys).
    // Loading or failed, the bar cannot hide, so it is no layer for Back to peel.
    let capsule_up_now = move || untrack(|| !hide_chrome() && !busy());
    {
        let strip_layout_timer = strip_layout_timer.clone();
        create_effect(move |_| {
            let on = strip.get();
            if let Some(old) = strip_layout_timer.borrow_mut().take() {
                old.clear();
            }
            if on {
                strip_layout.set(true);
            } else if let Ok(handle) = leptos::leptos_dom::helpers::set_timeout_with_handle(
                move || strip_layout.set(false),
                std::time::Duration::from_millis(STRIP_FADE_MS as u64),
            ) {
                *strip_layout_timer.borrow_mut() = Some(handle);
            }
        });
    }
    // The strip goes by itself SEEK_STRIP_MS after the last seek.
    let end_strip: Rc<dyn Fn()> = {
        let strip_timer = strip_timer.clone();
        Rc::new(move || {
            strip.set(false);
            if let Some(old) = strip_timer.borrow_mut().take() {
                old.clear();
            }
        })
    };
    if let Some(keys) = keys {
        let wake = wake.clone();
        let strip_timer = strip_timer.clone();
        let end_strip = end_strip.clone();
        create_effect(move |prev: Option<u32>| {
            let (n, dir) = keys.get();
            if prev.is_none() || prev == Some(n) {
                return n;
            }
            // What is on screen before this key: the key means what it does there.
            let layer = if panel_open.get_untracked() {
                ChromeLayer::Panel
            } else if bar_has_focus() {
                ChromeLayer::Bar
            } else if dom_nav::has_focus(CONTROLS_SCOPE) {
                ChromeLayer::Buttons
            } else if capsule_up_now() {
                ChromeLayer::Shown
            } else if strip.get_untracked() {
                ChromeLayer::Strip
            } else {
                ChromeLayer::Hidden
            };
            let key = player_key(dir, layer);
            hovering.set(false);
            if !matches!(key, PlayerKey::HideChrome) {
                wake();
            }
            if !matches!(key, PlayerKey::HideChrome | PlayerKey::SeekStrip(_)) {
                dismissed.set(false);
                end_strip();
            }
            match key {
                PlayerKey::Seek(by) => {
                    if let Some(video) = video_ref.get_untracked() {
                        seek_to(seek_target(video.current_time(), by, video.duration()));
                    }
                }
                PlayerKey::SeekStrip(by) => {
                    if let Some(video) = video_ref.get_untracked() {
                        let at = position.get_untracked();
                        if !strip.get_untracked() {
                            strip_origin.set_value(at);
                        }
                        let target = seek_target(at, by, video.duration());
                        seek_to(target);
                        seek_delta.set(target - strip_origin.get_value());
                        // Only the strip shows, not the whole bar.
                        dismissed.set(true);
                        strip.set(true);
                        if let Some(old) = strip_timer.borrow_mut().take() {
                            old.clear();
                        }
                        if let Ok(handle) = leptos::leptos_dom::helpers::set_timeout_with_handle(
                            move || strip.set(false),
                            std::time::Duration::from_millis(SEEK_STRIP_MS as u64),
                        ) {
                            *strip_timer.borrow_mut() = Some(handle);
                        }
                    }
                }
                PlayerKey::TogglePause => toggle_pause(),
                PlayerKey::ToggleAndEnter => {
                    toggle_pause();
                    dom_nav::enter_at(CONTROLS_SCOPE, ".capsule-play");
                }
                // Always play/pause, whichever button was focused last time.
                PlayerKey::EnterControls => {
                    dom_nav::enter_at(CONTROLS_SCOPE, ".capsule-play");
                }
                PlayerKey::StepControls(d) => dom_nav::step(CONTROLS_SCOPE, d),
                // "Ljud & text" focuses the panel it opens itself (open_panel).
                PlayerKey::ActivateControl => {
                    dom_nav::activate(CONTROLS_SCOPE);
                }
                PlayerKey::EnterBar => {
                    if let Some(bar) = gloo_utils::document()
                        .query_selector(BAR_SELECTOR)
                        .ok()
                        .flatten()
                        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
                    {
                        let _ = bar.focus();
                    }
                }
                PlayerKey::HideChrome => {
                    if dom_nav::has_focus(CONTROLS_SCOPE) {
                        dom_nav::release(CONTROLS_SCOPE);
                    }
                    if bar_has_focus() {
                        if let Some(el) = gloo_utils::document()
                            .active_element()
                            .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
                        {
                            let _ = el.blur();
                        }
                    }
                    end_strip();
                    dismissed.set(true);
                }
                PlayerKey::OpenPanel => open_panel(),
                PlayerKey::StepMenu(d) => {
                    // With focus nowhere (a pointer click took it), whichever
                    // column there is: an audio-only film has no subtitles.
                    let column = if dom_nav::has_focus(AUDIO_COLUMN) {
                        AUDIO_COLUMN
                    } else if dom_nav::has_focus(SUBS_COLUMN) || dom_nav::has_controls(SUBS_COLUMN) {
                        SUBS_COLUMN
                    } else {
                        AUDIO_COLUMN
                    };
                    dom_nav::step(column, d);
                }
                // Ljud is the left column, Undertexter the right one.
                PlayerKey::SwitchColumn(d) => {
                    let target = match d {
                        Direction::Left => AUDIO_COLUMN,
                        _ => SUBS_COLUMN,
                    };
                    if dom_nav::has_controls(target) && !dom_nav::has_focus(target) {
                        dom_nav::enter(target, &panel_key());
                    }
                }
                PlayerKey::ActivateMenu => {
                    dom_nav::activate(PANEL_SCOPE);
                    on_controls.set(false);
                }
                PlayerKey::CloseMenu => {
                    panel_open.set(false);
                    // Back to the button that opened it, so the next Back hides the bar.
                    dom_nav::enter_at(CONTROLS_SCOPE, ".capsule-tracks");
                }
                PlayerKey::Close => on_close.call(()),
                PlayerKey::Nothing => {}
            }
            on_controls.set(dom_nav::has_focus(CONTROLS_SCOPE) || bar_has_focus());
            n
        });
    }
    let capsule_up = create_memo(move |_| !hide_chrome());

    // "slutar" follows the wall clock while the capsule is up, paused included.
    let clock = create_rw_signal(now_minutes_of_day());
    let clock_timer: Rc<RefCell<Option<leptos::leptos_dom::helpers::IntervalHandle>>> =
        Rc::new(RefCell::new(None));
    {
        let clock_timer = clock_timer.clone();
        create_effect(move |_| {
            let up = capsule_up.get();
            if let Some(old) = clock_timer.borrow_mut().take() {
                old.clear();
            }
            if up {
                clock.set(now_minutes_of_day());
                if let Ok(handle) = leptos::leptos_dom::helpers::set_interval_with_handle(
                    move || clock.set(now_minutes_of_day()),
                    std::time::Duration::from_secs(1),
                ) {
                    *clock_timer.borrow_mut() = Some(handle);
                }
            }
        });
    }
    on_cleanup(move || {
        if let Some(handle) = clock_timer.borrow_mut().take() {
            handle.clear();
        }
    });
    let on_hover = {
        let wake = wake.clone();
        Callback::new(move |over: bool| {
            hovering.set(over);
            // Leaving starts the idle countdown afresh.
            if !over {
                wake();
            }
        })
    };
    // A click on the film only brings the capsule up; it never pauses, so a
    // wobbly air mouse can't stop the film by accident.
    // A click outside the panel and the capsule also closes an open panel, the
    // pointer's way out of it.
    let on_scrim_click = {
        let wake = wake.clone();
        move |ev: ev::MouseEvent| {
            wake();
            let inside = ev
                .target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                .map(|el| {
                    el.closest(PANEL_SCOPE).ok().flatten().is_some()
                        || el.closest(CONTROLS_SCOPE).ok().flatten().is_some()
                })
                .unwrap_or(false);
            if !inside && panel_open.get_untracked() {
                panel_open.set(false);
            }
        }
    };
    // Focus leaving the capsule (a pointer click on the film after the remote
    // put it there) lets the capsule idle out again.
    let on_focusout = move |ev: ev::FocusEvent| {
        let into_capsule = ev
            .related_target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .map(|el| el.closest(CONTROLS_SCOPE).ok().flatten().is_some())
            .unwrap_or(false);
        if !into_capsule && on_controls.get_untracked() {
            on_controls.set(false);
        }
    };
    // The pill toggles: a pointer can close the panel where it opened it.
    let on_tracks = move || {
        if panel_open.get_untracked() {
            panel_open.set(false);
        } else {
            open_panel();
        }
    };
    let show_tracks = Signal::derive(move || {
        audio_switchable(&audio_tracks.get()) || !subtitles.get().is_empty()
    });

    let base_for_tracks = base.clone();
    view! {
        <div class="player-scrim" class:held=move || held.map(|h| h.get()).unwrap_or(false)
            class:player-idle=hide_chrome
            data-testid="player"
            on:click=on_scrim_click
            on:focusout=on_focusout>
            <video node_ref=video_ref class="player-video"
                autoplay=move || !held.map(|h| h.get_untracked()).unwrap_or(false)
                playsinline=true
                crossorigin="anonymous"
                on:loadedmetadata=on_loadedmetadata
                on:canplay=on_canplay
                on:playing=on_playing
                on:waiting=on_waiting
                on:error=on_video_error
                on:pause=on_pause
                on:play=on_play
                on:seeked=on_seeked
                on:timeupdate=on_timeupdate
                on:durationchange=on_durationchange
                on:progress=on_progress
                on:ended=move |_| {
                    if let Some(cb) = on_ended {
                        cb.call(());
                    }
                }>
                {move || {
                    let base = base_for_tracks.clone();
                    subtitles.get().into_iter()
                        .filter_map(|t| t.url.clone().map(|u| (t, u)))
                        .map(|(t, u)| {
                            // Absolute src: a relative path would resolve
                            // against the UI origin, not the backend.
                            let src = resolve_image_url(&base, &u);
                            view! {
                                <track kind="subtitles" src=src
                                    srclang=t.language.clone().unwrap_or_default()
                                    label=subtitle_label(&t)
                                    data-sub-index=t.index.to_string() />
                            }
                        })
                        .collect_view()
                }}
            </video>
            <SubtitleLayer lines=cue_text.into() raised=capsule_up.into() />
            {move || (status.get() == PlayerStatus::Loading).then(|| view! {
                <div class="player-spinner" data-testid="player-spinner"></div>
            })}
            {move || match status.get() {
                PlayerStatus::Error(detail) => Some(view! {
                    <div class="player-error" data-testid="player-error">
                        <p class="player-error-title">{move || t::player_failed()}</p>
                        <p class="player-error-detail">{detail}</p>
                    </div>
                }),
                PlayerStatus::StreamFailed => Some(view! {
                    <div class="player-error" data-testid="player-error">
                        <p class="player-error-title">{move || t::player_failed()}</p>
                        <p class="player-error-detail">{move || t::player_stream_failed()}</p>
                    </div>
                }),
                _ => None,
            }}
            <PlayerCapsule
                title=title
                subtitle=subtitle
                position=position.into()
                duration=duration.into()
                buffered=buffered.into()
                paused=paused.into()
                show_tracks=show_tracks
                clock=clock.into()
                on_toggle=Callback::new(move |_| toggle_pause())
                // A zero-length seek_target only clamps: never past the end.
                on_seek_to=Callback::new(move |to: f64| seek_to(seek_target(to, 0.0, duration.get_untracked())))
                on_tracks=Callback::new(move |_| on_tracks())
                on_hover=on_hover
                strip=Signal::derive(move || strip_layout.get() && hide_chrome())
                strip_shown=Signal::derive(move || strip.get() && hide_chrome())
                seek_label=Signal::derive(move || strip.get().then(|| format_seek_delta(seek_delta.get()))) />
            {move || panel_open.get().then(|| view! {
                <TrackPanel
                    audio=audio_tracks.into()
                    active_audio=Signal::derive(move || chosen_audio.get().or(default_audio.get()))
                    subtitles=subtitles.into()
                    active_sub=active_sub.into()
                    on_audio=on_audio_select
                    on_sub=on_sub_select />
            })}
        </div>
    }
}
