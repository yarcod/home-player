use crate::api::negotiate_play;
use crate::config::resolve_image_url;
use crate::player::{
    attach_source, detect_audio_codecs, detect_video_codecs, is_negotiation_url,
    negotiation_request_url, AttachHandle,
};
use crate::reporter::{resume_seconds, send_report, spawn_progress_loop, ReportContext};
use leptos::*;
use leptos::html::Video;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use web_sys::HtmlVideoElement;

#[component]
pub fn PlayerView(url: String, base: String, on_close: Callback<()>) -> impl IntoView {
    let video_ref: NodeRef<Video> = create_node_ref();
    let attach_handle: Rc<RefCell<Option<AttachHandle>>> = Rc::new(RefCell::new(None));
    let report_ctx: Rc<RefCell<Option<Rc<ReportContext>>>> = Rc::new(RefCell::new(None));
    let resume_to: Rc<Cell<Option<f64>>> = Rc::new(Cell::new(None));
    let alive = Rc::new(Cell::new(true));
    let started_sent = Rc::new(Cell::new(false));
    // Read continuously so the final "stopped" report has a position even if
    // the <video> node is already gone during cleanup.
    let last_position = Rc::new(Cell::new(0.0_f64));

    {
        let base = base.clone();
        let url = url.clone();
        let attach_handle = attach_handle.clone();
        let report_ctx = report_ctx.clone();
        let resume_to = resume_to.clone();
        create_effect(move |_| {
            if let Some(el) = video_ref.get() {
                let video: HtmlVideoElement = (*el).clone();
                let base = base.clone();
                let url = url.clone();
                let attach_handle = attach_handle.clone();
                let report_ctx = report_ctx.clone();
                let resume_to = resume_to.clone();
                if is_negotiation_url(&url) {
                    // /play action: ask the backend for a stream negotiated
                    // against this webview's decodable codecs, then attach.
                    spawn_local(async move {
                        let request = negotiation_request_url(
                            &base,
                            &url,
                            &detect_video_codecs(),
                            &detect_audio_codecs(),
                        );
                        match negotiate_play(&request).await {
                            Ok(res) => {
                                if let Some(sess) = res.session {
                                    resume_to.set(resume_seconds(sess.resume_ticks));
                                    report_ctx.replace(Some(Rc::new(ReportContext {
                                        report_url: resolve_image_url(&base, &sess.report_url),
                                        play_session_id: sess.play_session_id,
                                        media_source_id: sess.media_source_id,
                                        play_method: res.play_method.clone(),
                                        runtime_ticks: sess.runtime_ticks.unwrap_or(0),
                                    })));
                                }
                                let resolved = resolve_image_url(&base, &res.url);
                                attach_handle.replace(Some(attach_source(&video, &resolved)));
                            }
                            Err(e) => logging::error!("playback negotiation failed: {e}"),
                        }
                    });
                } else {
                    // The backend emits relative /stream/... action URLs;
                    // resolve them against the backend base or the request
                    // goes to whatever host serves the UI.
                    let resolved = resolve_image_url(&base, &url);
                    attach_handle.replace(Some(attach_source(&video, &resolved)));
                }
            }
        });
    }

    // Resume before any report can fire: loadedmetadata precedes `playing`,
    // so a saved position is never clobbered by a position-0 report.
    let on_loadedmetadata = {
        let resume_to = resume_to.clone();
        move |_| {
            if let (Some(secs), Some(el)) = (resume_to.take(), video_ref.get_untracked()) {
                el.set_current_time(secs);
            }
        }
    };

    // First `playing` event: session is live — report started, start the loop.
    let on_playing = {
        let report_ctx = report_ctx.clone();
        let started_sent = started_sent.clone();
        let alive = alive.clone();
        move |_| {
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
                spawn_progress_loop(ctx, video, alive.clone());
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

    {
        let alive = alive.clone();
        let report_ctx = report_ctx.clone();
        let started_sent = started_sent.clone();
        let attach_handle = attach_handle.clone();
        let last_position = last_position.clone();
        on_cleanup(move || {
            alive.set(false);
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
        move |_| progress_now()
    };
    let on_play = {
        let progress_now = progress_now.clone();
        move |_| progress_now()
    };
    let on_seeked = move |_| progress_now();

    view! {
        <div class="player-scrim" data-testid="player">
            <video node_ref=video_ref class="player-video" controls autoplay=true playsinline=true
                on:loadedmetadata=on_loadedmetadata
                on:playing=on_playing
                on:pause=on_pause
                on:play=on_play
                on:seeked=on_seeked
                on:timeupdate=on_timeupdate />
            <button class="player-close" data-testid="player-close"
                on:click=move |_| on_close.call(())>"Close"</button>
        </div>
    }
}
