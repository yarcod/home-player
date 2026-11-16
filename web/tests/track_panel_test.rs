use home_player_web::api::{AudioTrack, SubtitleTrack};
use home_player_web::components::track_panel::{
    audio_label, audio_switchable, subtitle_label, TrackPanel,
};
use leptos::Callback;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn audio(index: i64, title: &str) -> AudioTrack {
    AudioTrack {
        index,
        language: Some("eng".into()),
        title: Some(title.into()),
        channels: Some(6),
        codec: Some("eac3".into()),
    }
}

fn text_track(index: i64, title: &str) -> SubtitleTrack {
    SubtitleTrack {
        index,
        language: Some("eng".into()),
        title: Some(title.into()),
        codec: Some("subrip".into()),
        is_text: true,
        url: Some(format!("/stream/jellyfin/Videos/i/ms/Subtitles/{index}/Stream.vtt")),
    }
}

fn bitmap_track(index: i64) -> SubtitleTrack {
    SubtitleTrack {
        index,
        language: None,
        title: Some("Undefined - DVDSUB".into()),
        codec: Some("DVDSUB".into()),
        is_text: false,
        url: None,
    }
}

// ─── labels (pure) ──────────────────────────────────────────────────────────

#[wasm_bindgen_test]
fn subtitle_label_prefers_display_title() {
    assert_eq!(subtitle_label(&text_track(2, "English - SUBRIP")), "English - SUBRIP");
}

#[wasm_bindgen_test]
fn subtitle_label_falls_back_to_language_then_index() {
    let mut t = text_track(2, "x");
    t.title = None;
    assert_eq!(subtitle_label(&t), "eng");
    t.language = None;
    home_player_web::i18n::set_language("en");
    assert_eq!(subtitle_label(&t), "Track 2");
    home_player_web::i18n::set_language("sv");
    assert_eq!(subtitle_label(&t), "Spår 2");
}

#[wasm_bindgen_test]
fn audio_label_prefers_display_title() {
    assert_eq!(
        audio_label(&audio(1, "English - Dolby Digital+ - 5.1")),
        "English - Dolby Digital+ - 5.1"
    );
}

#[wasm_bindgen_test]
fn audio_label_falls_back_to_language_then_index() {
    let mut t = audio(1, "x");
    t.title = None;
    assert_eq!(audio_label(&t), "eng");
    t.language = None;
    home_player_web::i18n::set_language("en");
    assert_eq!(audio_label(&t), "Track 1");
    home_player_web::i18n::set_language("sv");
    assert_eq!(audio_label(&t), "Spår 1");
}

#[wasm_bindgen_test]
fn switchable_only_with_more_than_one_track() {
    assert!(!audio_switchable(&[]));
    assert!(!audio_switchable(&[audio(1, "English")]));
    assert!(audio_switchable(&[audio(1, "English"), audio(2, "Español")]));
}

// ─── TrackPanel DOM ─────────────────────────────────────────────────────────

fn mount_container() -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    container
}

fn remove_container(container: &web_sys::HtmlElement) {
    web_sys::window().unwrap().document().unwrap().body().unwrap().remove_child(container).unwrap();
}

fn mount_panel(
    container: &web_sys::HtmlElement,
    audio: Vec<AudioTrack>,
    active_audio: Option<i64>,
    subtitles: Vec<SubtitleTrack>,
    active_sub: Option<i64>,
    on_audio: Callback<i64>,
    on_sub: Callback<Option<i64>>,
) {
    leptos::mount_to(container.clone(), move || {
        use leptos::create_rw_signal;
        let audio = create_rw_signal(audio).into();
        let active_audio = create_rw_signal(active_audio).into();
        let subtitles = create_rw_signal(subtitles).into();
        let active_sub = create_rw_signal(active_sub).into();
        leptos::view! {
            <TrackPanel audio active_audio subtitles active_sub on_audio on_sub />
        }
    });
}

fn has(container: &web_sys::HtmlElement, selector: &str) -> bool {
    container.query_selector(selector).unwrap().is_some()
}

fn text(container: &web_sys::HtmlElement, selector: &str) -> String {
    container
        .query_selector(selector)
        .unwrap()
        .unwrap_or_else(|| panic!("{selector} must be present"))
        .text_content()
        .unwrap_or_default()
}

fn click(container: &web_sys::HtmlElement, selector: &str) {
    container
        .query_selector(selector)
        .unwrap()
        .unwrap_or_else(|| panic!("{selector} must be present"))
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap()
        .click();
}

fn is_active(container: &web_sys::HtmlElement, selector: &str) -> bool {
    container
        .query_selector(selector)
        .unwrap()
        .unwrap_or_else(|| panic!("{selector} must be present"))
        .get_attribute("class")
        .unwrap_or_default()
        .split_whitespace()
        .any(|c| c == "active")
}

fn noop_audio() -> Callback<i64> {
    Callback::new(|_| {})
}
fn noop_sub() -> Callback<Option<i64>> {
    Callback::new(|_| {})
}

#[wasm_bindgen_test]
fn panel_shows_both_columns() {
    home_player_web::i18n::set_language("en");
    let c = mount_container();
    mount_panel(
        &c,
        vec![audio(1, "English"), audio(2, "Español")],
        Some(1),
        vec![text_track(3, "English")],
        None,
        noop_audio(),
        noop_sub(),
    );
    assert!(has(&c, "[data-testid='track-panel'].track-panel"));
    assert_eq!(text(&c, ".track-col-audio h2"), "Audio");
    assert_eq!(text(&c, ".track-col-subs h2"), "Subtitles");
    remove_container(&c);
}

#[wasm_bindgen_test]
fn panel_hides_audio_column_with_one_track() {
    let c = mount_container();
    mount_panel(&c, vec![audio(1, "English")], Some(1), vec![text_track(3, "English")], None, noop_audio(), noop_sub());
    assert!(!has(&c, ".track-col-audio"));
    assert!(has(&c, ".track-col-subs"));
    remove_container(&c);
}

#[wasm_bindgen_test]
fn panel_hides_subtitle_column_without_subtitles() {
    let c = mount_container();
    mount_panel(&c, vec![audio(1, "English"), audio(2, "Español")], Some(1), vec![], None, noop_audio(), noop_sub());
    assert!(has(&c, ".track-col-audio"));
    assert!(!has(&c, ".track-col-subs"));
    remove_container(&c);
}

#[wasm_bindgen_test]
fn panel_selecting_subtitle_calls_back_and_stays_open() {
    let c = mount_container();
    let picked: Rc<RefCell<Vec<Option<i64>>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = picked.clone();
    mount_panel(
        &c,
        vec![],
        None,
        vec![text_track(2, "English"), text_track(3, "Svenska")],
        Some(2),
        noop_audio(),
        Callback::new(move |s| sink.borrow_mut().push(s)),
    );
    click(&c, "[data-testid='subtitle-option-3']");
    click(&c, "[data-testid='subtitle-off']");
    assert_eq!(*picked.borrow(), vec![Some(3), None]);
    assert!(has(&c, "[data-testid='track-panel']"), "panel must stay in the DOM");
    remove_container(&c);
}

#[wasm_bindgen_test]
fn panel_selecting_audio_calls_back_with_index() {
    let c = mount_container();
    let picked: Rc<RefCell<Vec<i64>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = picked.clone();
    mount_panel(
        &c,
        vec![audio(1, "English"), audio(2, "Español")],
        Some(1),
        vec![],
        None,
        Callback::new(move |i| sink.borrow_mut().push(i)),
        noop_sub(),
    );
    click(&c, "[data-testid='audio-option-2']");
    assert_eq!(*picked.borrow(), vec![2]);
    assert!(!has(&c, "[data-testid='audio-off']"), "audio has no Off");
    remove_container(&c);
}

#[wasm_bindgen_test]
fn panel_marks_active_choices_and_primary() {
    let c = mount_container();
    mount_panel(
        &c,
        vec![audio(1, "English"), audio(2, "Español")],
        Some(2),
        vec![text_track(3, "English")],
        Some(3),
        noop_audio(),
        noop_sub(),
    );
    assert!(is_active(&c, "[data-testid='audio-option-2']"));
    assert!(!is_active(&c, "[data-testid='audio-option-1']"));
    assert!(is_active(&c, "[data-testid='subtitle-option-3']"));
    assert!(!is_active(&c, "[data-testid='subtitle-off']"));
    assert!(has(&c, "[data-testid='audio-option-2'][data-primary]"));
    assert!(has(&c, "[data-testid='subtitle-option-3'][data-primary]"));
    assert!(!has(&c, "[data-testid='subtitle-off'][data-primary]"));
    remove_container(&c);
}

#[wasm_bindgen_test]
fn panel_off_is_active_when_no_subtitle_selected() {
    let c = mount_container();
    mount_panel(&c, vec![], None, vec![text_track(3, "English")], None, noop_audio(), noop_sub());
    assert!(is_active(&c, "[data-testid='subtitle-off']"));
    assert!(has(&c, "[data-testid='subtitle-off'][data-primary]"));
    remove_container(&c);
}

#[wasm_bindgen_test]
fn bitmap_track_shows_burnin_warning_text_track_does_not() {
    home_player_web::i18n::set_language("en");
    let c = mount_container();
    mount_panel(&c, vec![], None, vec![text_track(2, "English"), bitmap_track(0)], None, noop_audio(), noop_sub());
    assert!(text(&c, "[data-testid='subtitle-option-0']").contains("Burns in on the server"));
    assert!(!text(&c, "[data-testid='subtitle-option-2']").contains("Burns in"));
    remove_container(&c);
}

#[wasm_bindgen_test]
fn panel_is_swedish_and_follows_a_language_switch() {
    home_player_web::i18n::init("http://127.0.0.1:1");
    home_player_web::i18n::set_language("sv");
    let c = mount_container();
    mount_panel(
        &c,
        vec![audio(1, "English"), audio(2, "Español")],
        Some(1),
        vec![bitmap_track(0)],
        None,
        noop_audio(),
        noop_sub(),
    );
    assert_eq!(text(&c, ".track-col-audio h2"), "Ljud");
    assert_eq!(text(&c, ".track-col-subs h2"), "Undertexter");
    assert_eq!(text(&c, "[data-testid='subtitle-off']"), "Av");
    assert!(text(&c, "[data-testid='subtitle-option-0']").contains("Bränns in på servern"));
    home_player_web::i18n::set_language("en");
    assert_eq!(text(&c, ".track-col-audio h2"), "Audio");
    assert_eq!(text(&c, ".track-col-subs h2"), "Subtitles");
    assert_eq!(text(&c, "[data-testid='subtitle-off']"), "Off");
    home_player_web::i18n::set_language("sv");
    remove_container(&c);
}

// ─── PlayerView wiring (remote keys) ────────────────────────────────────────

mod wiring {
    use gloo_timers::future::TimeoutFuture;
    use home_player_web::components::player_view::PlayerView;
    use home_player_web::nav::Direction;
    use leptos::Callback;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_test::*;

    fn mock_play(audio: usize, subs: usize) {
        let audio_json: Vec<String> = (1..=audio)
            .map(|i| format!("{{index: {i}, language: 'eng', title: 'Audio {i}'}}"))
            .collect();
        let sub_json: Vec<String> = (0..subs)
            .map(|i| {
                format!(
                    "{{index: {}, language: 'eng', title: 'Sub {i}', codec: 'subrip', is_text: true, url: '/s/{i}.vtt'}}",
                    10 + i
                )
            })
            .collect();
        js_sys::eval(&format!(
            r#"
            window.__realFetch = window.fetch;
            window.fetch = (input) => {{
                const url = typeof input === 'string' ? input : input.url;
                if (url.includes('/report') || url.includes('/system/')) {{
                    return Promise.resolve(new Response('{{}}'));
                }}
                return Promise.resolve(new Response(JSON.stringify({{
                    url: 'http://example.com/v.mp4', play_method: 'direct',
                    audio_tracks: [{}], audio_stream_index: 1, subtitles: [{}],
                    session: {{report_url: '/report/x', play_session_id: 's', media_source_id: 'm',
                               runtime_ticks: 1000, resume_ticks: 0}},
                }}), {{headers: {{'Content-Type': 'application/json'}}}}));
            }};
            "#,
            audio_json.join(","),
            sub_json.join(",")
        ))
        .unwrap();
    }

    fn unmock() {
        js_sys::eval("window.fetch = window.__realFetch; delete window.__realFetch").unwrap();
    }

    fn press(keys: leptos::RwSignal<(u32, Direction)>, dir: Direction) {
        use leptos::SignalUpdate;
        keys.update(|(n, d)| {
            *n += 1;
            *d = dir;
        });
    }

    async fn mount(
        audio: usize,
        subs: usize,
    ) -> (web_sys::HtmlElement, leptos::RwSignal<(u32, Direction)>) {
        mock_play(audio, subs);
        let doc = web_sys::window().unwrap().document().unwrap();
        let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
        doc.body().unwrap().append_child(&container).unwrap();
        let keys = leptos::create_rw_signal((0u32, Direction::Back));
        leptos::mount_to(container.clone(), move || {
            leptos::view! {
                <PlayerView play_pause=leptos::create_rw_signal(0u32) url="/play/jellyfin/abc".to_string()
                    base="http://127.0.0.1:9600".to_string() keys on_close=Callback::new(|_| {}) />
            }
        });
        TimeoutFuture::new(80).await;
        (container, keys)
    }

    fn focused_testid() -> Option<String> {
        web_sys::window()
            .unwrap()
            .document()
            .unwrap()
            .active_element()
            .and_then(|e| e.get_attribute("data-testid"))
    }

    fn panel_open(container: &web_sys::HtmlElement) -> bool {
        container.query_selector("[data-testid='track-panel']").unwrap().is_some()
    }

    #[wasm_bindgen_test]
    async fn menu_key_opens_the_panel_on_subtitles_and_columns_switch() {
        let (c, keys) = mount(2, 2).await;
        press(keys, Direction::Menu);
        TimeoutFuture::new(30).await;
        assert!(panel_open(&c));
        assert_eq!(focused_testid().as_deref(), Some("subtitle-off"), "subtitle column first, on the active choice");
        press(keys, Direction::Down);
        TimeoutFuture::new(10).await;
        assert_eq!(focused_testid().as_deref(), Some("subtitle-option-10"));
        press(keys, Direction::Left);
        TimeoutFuture::new(10).await;
        assert_eq!(focused_testid().as_deref(), Some("audio-option-1"), "Left goes to Ljud");
        press(keys, Direction::Down);
        TimeoutFuture::new(10).await;
        assert_eq!(focused_testid().as_deref(), Some("audio-option-2"));
        press(keys, Direction::Right);
        TimeoutFuture::new(10).await;
        assert_eq!(focused_testid().as_deref(), Some("subtitle-off"), "Right goes back to Undertexter");
        press(keys, Direction::Back);
        TimeoutFuture::new(10).await;
        assert!(!panel_open(&c));
        c.remove();
        unmock();
    }

    /// The capsule's "Ljud & text" pill opens the panel and puts focus in it,
    /// as the menu key does.
    #[wasm_bindgen_test]
    async fn capsule_tracks_pill_opens_the_panel_focused() {
        let (c, keys) = mount(2, 2).await;
        press(keys, Direction::Up);
        TimeoutFuture::new(10).await;
        press(keys, Direction::Right);
        TimeoutFuture::new(10).await;
        assert_eq!(focused_testid().as_deref(), Some("player-tracks"));
        press(keys, Direction::Select);
        TimeoutFuture::new(30).await;
        assert!(panel_open(&c));
        assert_eq!(focused_testid().as_deref(), Some("subtitle-off"));
        c.remove();
        unmock();
    }

    #[wasm_bindgen_test]
    async fn audio_only_film_opens_the_panel_on_audio() {
        let (c, keys) = mount(2, 0).await;
        press(keys, Direction::Menu);
        TimeoutFuture::new(30).await;
        assert!(panel_open(&c));
        assert_eq!(focused_testid().as_deref(), Some("audio-option-1"));
        c.remove();
        unmock();
    }

    #[wasm_bindgen_test]
    async fn nothing_to_choose_means_no_panel() {
        let (c, keys) = mount(1, 0).await;
        press(keys, Direction::Menu);
        TimeoutFuture::new(30).await;
        assert!(!panel_open(&c));
        c.remove();
        unmock();
    }

    #[wasm_bindgen_test]
    async fn ok_picks_and_keeps_the_panel_open_with_the_marker_moved() {
        let (c, keys) = mount(1, 2).await;
        press(keys, Direction::Menu);
        TimeoutFuture::new(30).await;
        press(keys, Direction::Down);
        TimeoutFuture::new(10).await;
        press(keys, Direction::Select);
        TimeoutFuture::new(30).await;
        assert!(panel_open(&c), "panel stays open after a pick");
        let marked = c.query_selector(".track-panel .track-option.active").unwrap().unwrap();
        assert_eq!(marked.get_attribute("data-testid").as_deref(), Some("subtitle-option-10"));
        assert_eq!(focused_testid().as_deref(), Some("subtitle-option-10"), "focus survives the re-render");
        c.remove();
        unmock();
    }

    #[wasm_bindgen_test]
    async fn ok_on_audio_keeps_focus_after_the_session_restarts() {
        let (c, keys) = mount(2, 1).await;
        press(keys, Direction::Menu);
        TimeoutFuture::new(30).await;
        let panel_before = c.query_selector("[data-testid='track-panel']").unwrap().unwrap();
        press(keys, Direction::Left);
        TimeoutFuture::new(10).await;
        press(keys, Direction::Down);
        TimeoutFuture::new(10).await;
        assert_eq!(focused_testid().as_deref(), Some("audio-option-2"));
        press(keys, Direction::Select);
        // The restart renegotiates (mocked /play) and sets the lists again.
        TimeoutFuture::new(200).await;
        assert_eq!(focused_testid().as_deref(), Some("audio-option-2"), "focus survives the restart");
        let panel_after = c.query_selector("[data-testid='track-panel']").unwrap().unwrap();
        assert!(panel_before.is_same_node(Some(&panel_after)), "panel must not be rebuilt");
        let marked = c.query_selector(".track-col-audio .track-option.active").unwrap().unwrap();
        assert_eq!(marked.get_attribute("data-testid").as_deref(), Some("audio-option-2"));
        // And the keys still work from there.
        press(keys, Direction::Up);
        TimeoutFuture::new(10).await;
        assert_eq!(focused_testid().as_deref(), Some("audio-option-1"));
        c.remove();
        unmock();
    }
}
