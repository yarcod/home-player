use crate::api::{negotiate_play, AudioTrack, SubtitleTrack};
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
use crate::player_fmt::{cue_lines, CueSpan};
use crate::player_keys::{player_key, seek_target, PlayerKey, AUDIO_COLUMN, CONTROLS_SCOPE, PANEL_SCOPE, SUBS_COLUMN};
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

/// A fresh number for each opening of the track panel, shared by all players:
/// `dom_nav` remembers its position per key, and a reused key would bring back
/// the last film's choice.
fn next_panel_gen() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static GEN: AtomicU32 = AtomicU32::new(0);
    GEN.fetch_add(1, Ordering::Relaxed) + 1
}

/// Whether the player's own buttons and the pointer are hidden. Only while
/// the film is actually playing and nobody has touched anything for
/// `CHROME_IDLE_MS`: paused, an open track panel, the spinner and an error all
/// keep them up. The native video controls hide themselves on the same cue.
pub fn chrome_hidden(playing: bool, idle: bool, menu_open: bool, busy: bool) -> bool {
    playing && idle && !menu_open && !busy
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
        move |_| {
            if let Some(el) = video_ref.get_untracked() {
                if let Some(secs) = resume_to.take() {
                    el.set_current_time(secs);
                }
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
    create_effect(move |prev: Option<bool>| {
        let is_held = held.map(|h| h.get()).unwrap_or(false);
        let was = prev.unwrap_or(was_held);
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

    // First `playing` event: session is live — report started, start the loop.
    let on_playing = {
        let report_ctx = report_ctx.clone();
        let started_sent = started_sent.clone();
        let session_alive = session_alive.clone();
        let base = base.clone();
        move |_| {
            status.set(PlayerStatus::Ready);
            playing.set(true);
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
        move |_| {
            if let Some(el) = video_ref.get_untracked() {
                let t = el.current_time();
                if t.is_finite() && t > 0.0 {
                    last_position.set(t);
                }
            }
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
        Rc::new(move |burn_in, audio| {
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
            progress_now()
        }
    };
    let on_play = {
        let progress_now = progress_now.clone();
        move |_| progress_now()
    };
    let on_seeked = move |_| progress_now();

    // Transport keys go through the app's single input handler like
    // everything else, arriving here as a signal rather than as a second
    // keydown listener that would race the first.
    create_effect(move |prev: Option<u32>| {
        let tick = play_pause.get();
        // Mounting is not a keypress, so the first run only records the value.
        if prev.is_some() && prev != Some(tick) {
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

    // Auto-hide. `playing` follows the video's own events; `idle` turns on
    // CHROME_IDLE_MS after the last pointer move or key, so a remote switched
    // from air mouse to d-pad mid-film no longer leaves the pointer and Close
    // on top of it.
    let idle = create_rw_signal(false);
    let idle_timer: Rc<RefCell<Option<leptos::leptos_dom::helpers::TimeoutHandle>>> =
        Rc::new(RefCell::new(None));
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
    wake();
    let key_listener = {
        let wake = wake.clone();
        window_event_listener(ev::keydown, move |_| wake())
    };
    // Same-position moves are the browser re-announcing a pointer nobody
    // touched; they must not keep the chrome up.
    let pointer_listener = {
        let wake = wake.clone();
        let last = store_value((i32::MIN, i32::MIN));
        window_event_listener(ev::mousemove, move |ev| {
            let at = (ev.client_x(), ev.client_y());
            if last.get_value() != at {
                last.set_value(at);
                wake();
            }
        })
    };
    {
        let idle_timer = idle_timer.clone();
        on_cleanup(move || {
            key_listener.remove();
            pointer_listener.remove();
            if let Some(handle) = idle_timer.borrow_mut().take() {
                handle.clear();
            }
        });
    }
    // Focus on the player's own buttons, from the remote: they must not
    // fade out from under it.
    let on_controls = create_rw_signal(false);
    if let Some(keys) = keys {
        let wake = wake.clone();
        create_effect(move |prev: Option<u32>| {
            let (n, dir) = keys.get();
            if prev.is_none() || prev == Some(n) {
                return n;
            }
            wake();
            let menu = panel_open.get_untracked();
            let on_buttons = dom_nav::has_focus(CONTROLS_SCOPE);
            on_controls.set(on_buttons);
            match player_key(dir, menu, on_buttons) {
                PlayerKey::Seek(by) => {
                    if let Some(video) = video_ref.get_untracked() {
                        video.set_current_time(seek_target(video.current_time(), by, video.duration()));
                    }
                }
                PlayerKey::TogglePause => {
                    if let Some(video) = video_ref.get_untracked() {
                        if video.paused() {
                            let _ = video.play();
                        } else {
                            let _ = video.pause();
                        }
                    }
                }
                PlayerKey::EnterControls => {
                    dom_nav::enter(CONTROLS_SCOPE, "player-controls");
                    on_controls.set(dom_nav::has_focus(CONTROLS_SCOPE));
                }
                PlayerKey::StepControls(d) => dom_nav::step(CONTROLS_SCOPE, d),
                PlayerKey::ActivateControl => {
                    dom_nav::activate(CONTROLS_SCOPE);
                    // A menu it opened takes focus once it is drawn.
                    dom_nav::after_render(move || {
                        let column = if dom_nav::has_controls(SUBS_COLUMN) { SUBS_COLUMN } else { AUDIO_COLUMN };
                        dom_nav::enter(column, &panel_key());
                    });
                }
                PlayerKey::LeaveControls => {
                    dom_nav::release(CONTROLS_SCOPE);
                    on_controls.set(false);
                }
                PlayerKey::OpenPanel => {
                    if audio_switchable(&audio_tracks.get_untracked()) || !subtitles.get_untracked().is_empty() {
                        panel_gen.set(next_panel_gen());
                        panel_open.set(true);
                        dom_nav::after_render(move || {
                            // Subtitles first when there are any, else audio.
                            let column = if dom_nav::has_controls(SUBS_COLUMN) { SUBS_COLUMN } else { AUDIO_COLUMN };
                            dom_nav::enter(column, &panel_key());
                        });
                    }
                }
                PlayerKey::StepMenu(d) => {
                    let column = if dom_nav::has_focus(AUDIO_COLUMN) { AUDIO_COLUMN } else { SUBS_COLUMN };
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
                    on_controls.set(false);
                }
                PlayerKey::Close => on_close.call(()),
                PlayerKey::Nothing => {}
            }
            n
        });
    }
    // The panel is redrawn with the new active choice after every pick; put
    // focus back on the picked pill (the active one) in the same column.
    let refocus = move |column: &'static str| {
        dom_nav::after_render(move || dom_nav::enter(column, &panel_key()));
    };
    let open_panel = move || {
        panel_gen.set(next_panel_gen());
        panel_open.set(true);
    };
    let hide_chrome = move || {
        chrome_hidden(
            playing.get(),
            idle.get(),
            panel_open.get() || on_controls.get(),
            status.get() != PlayerStatus::Ready,
        )
    };

    let base_for_tracks = base.clone();
    view! {
        <div class="player-scrim" class:held=move || held.map(|h| h.get()).unwrap_or(false)
            class:player-idle=hide_chrome
            data-testid="player">
            <video node_ref=video_ref class="player-video" controls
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
            <SubtitleLayer lines=cue_text.into() raised=Signal::derive(move || !hide_chrome()) />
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
            <div class="player-controls-top">
                {move || audio_switchable(&audio_tracks.get()).then(|| view! {
                    <button class="player-audio" data-testid="player-audio" data-nav="audio"
                        on:click=move |_| open_panel()>{move || t::player_audio()}</button>
                })}
                {move || (!subtitles.get().is_empty()).then(|| view! {
                    <button class="player-subtitles" data-testid="player-subtitles" data-nav="subtitles" data-primary=""
                        on:click=move |_| open_panel()>{move || t::player_subtitles()}</button>
                })}
                <button class="player-close" data-testid="player-close" data-nav="close"
                    on:click=move |_| on_close.call(())>{move || t::player_close()}</button>
            </div>
            {move || panel_open.get().then(|| view! {
                <TrackPanel
                    audio=audio_tracks.get()
                    active_audio=chosen_audio.get().or(default_audio.get())
                    subtitles=subtitles.get()
                    active_sub=active_sub.get()
                    on_audio=Callback::new(move |sel| {
                        on_audio_select.call(sel);
                        refocus(AUDIO_COLUMN);
                    })
                    on_sub=Callback::new(move |sel| {
                        on_sub_select.call(sel);
                        refocus(SUBS_COLUMN);
                    }) />
            })}
        </div>
    }
}
