use home_player_web::game_state::{
    last_heard, parse_game_state, remember, Follow, Heard, ON_SCREEN_LIMIT_MS, STARTING_GRACE_MS,
};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn game_state_messages_are_read_and_nothing_else_is() {
    let msg = parse_game_state(r#"{"type":"game_state","item_id":"gamesync:steam-1","phase":"on_screen"}"#).unwrap();
    assert_eq!((msg.item_id.as_str(), msg.phase.as_str()), ("gamesync:steam-1", "on_screen"));
    assert_eq!(parse_game_state(r#"{"type":"rows_updated"}"#), None);
    assert_eq!(parse_game_state(r#"{"type":"launch_session","item_id":"x","phase":"ready"}"#), None);
    assert_eq!(parse_game_state("not json"), None);
}

#[wasm_bindgen_test]
fn what_was_last_heard_of_each_game_is_kept() {
    let msg = parse_game_state(r#"{"type":"game_state","item_id":"gamesync:kept","phase":"ended"}"#).unwrap();
    remember(&msg);
    assert_eq!(last_heard("gamesync:kept").as_deref(), Some("ended"));
    assert_eq!(last_heard("gamesync:never"), None);
}

#[wasm_bindgen_test]
fn without_game_sync_the_stream_shows_as_it_starts() {
    let mut follow = Follow::new("gamesync:a", None);
    assert_eq!(follow.stream_started(), None);
    assert!(!follow.waiting());
}

#[wasm_bindgen_test]
fn a_game_already_on_screen_shows_at_once() {
    // Resuming a game left running: game-sync says it's on screen already.
    let mut follow = Follow::new("gamesync:a", Some("on_screen"));
    assert_eq!(follow.stream_started(), None);
}

#[wasm_bindgen_test]
fn a_starting_game_is_held_until_it_is_on_screen() {
    let mut follow = Follow::new("gamesync:a", Some("idle"));
    assert_eq!(follow.hear("starting"), Heard::Nothing);
    assert_eq!(follow.stream_started(), Some(ON_SCREEN_LIMIT_MS));
    assert!(follow.waiting());
    assert!(!follow.due(STARTING_GRACE_MS));
    assert!(!follow.due(ON_SCREEN_LIMIT_MS - 1));
    assert!(follow.due(ON_SCREEN_LIMIT_MS));
    // Proton's hand-offs on the way in change nothing.
    assert_eq!(follow.hear("ended"), Heard::Nothing);
    assert_eq!(follow.hear("starting"), Heard::Nothing);
    assert_eq!(follow.hear("on_screen"), Heard::Reveal);
}

#[wasm_bindgen_test]
fn game_sync_without_word_of_the_game_gets_a_short_grace() {
    // A stale `ended` from the last time it was played: game-sync is there.
    let mut follow = Follow::new("gamesync:a", Some("ended"));
    assert_eq!(follow.stream_started(), Some(STARTING_GRACE_MS));
    assert!(follow.due(STARTING_GRACE_MS));
    // Its `starting` turning up within the grace holds it for the game.
    follow.hear("starting");
    assert!(!follow.due(STARTING_GRACE_MS));
    assert!(follow.due(ON_SCREEN_LIMIT_MS));
}

#[wasm_bindgen_test]
fn a_game_on_screen_before_the_stream_starts_shows_with_it() {
    let mut follow = Follow::new("gamesync:a", None);
    follow.hear("starting");
    // Not holding yet: nothing to reveal.
    assert_eq!(follow.hear("on_screen"), Heard::Nothing);
    assert_eq!(follow.stream_started(), None);
}

#[wasm_bindgen_test]
fn ended_brings_home_back_once_the_game_was_shown_and_only_once() {
    let mut follow = Follow::new("gamesync:a", Some("starting"));
    follow.stream_started();
    // Ended while still held is left to the stream's own end.
    assert_eq!(follow.hear("ended"), Heard::Nothing);
    follow.hear("on_screen");
    follow.revealed();
    assert!(!follow.waiting());
    assert_eq!(follow.hear("ended"), Heard::Return);
    assert_eq!(follow.hear("ended"), Heard::Nothing);
    // Back on screen within game-sync's settle wait: end what plays unseen, once.
    assert_eq!(follow.hear("on_screen"), Heard::EndStream);
    assert_eq!(follow.hear("on_screen"), Heard::Nothing);
}

mod launcher {
    use gloo_timers::future::TimeoutFuture;
    use home_player_web::components::details_page::Opening;
    use home_player_web::launcher::{LaunchStage, Launcher, Source};
    use home_player_web::motion::Rect;
    use home_player_web::transition::Phase;
    use leptos::*;
    use std::rc::Rc;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_test::*;

    const PIXEL: &str = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
    const GAME: &str = "gamesync:steam-400";

    fn source() -> Source {
        Source {
            picture: Some(PIXEL.into()),
            rect: Some(Rect { left: 100.0, top: 100.0, width: 200.0, height: 300.0 }),
            ..Default::default()
        }
    }

    /// A launcher on its stage, and a shell bridge that only records.
    fn setup() -> (Launcher, web_sys::HtmlElement) {
        js_sys::eval(
            r#"
            window.__bridgeCalls = [];
            const record = (name) => (arg) => {
                window.__bridgeCalls.push(arg === undefined ? name : name + " " + arg);
                return Promise.resolve();
            };
            window.__HOMEPLAYER_BRIDGE__ = {
                capabilities: () => [],
                stopStream: record("stopStream"),
                endStream: record("endStream"),
                holdFront: record("holdFront"),
                reveal: record("reveal"),
                bringFront: record("bringFront"),
            };
            "#,
        )
        .unwrap();
        let launcher = Launcher::new(create_rw_signal(None::<String>), create_rw_signal(None::<Opening>));
        let doc = web_sys::window().unwrap().document().unwrap();
        let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
        doc.body().unwrap().append_child(&container).unwrap();
        leptos::mount_to(container.clone(), move || view! { <LaunchStage launcher /> });
        (launcher, container)
    }

    fn calls() -> Vec<String> {
        let list = js_sys::eval("window.__bridgeCalls.splice(0)").unwrap();
        js_sys::Array::from(&list).iter().filter_map(|v| v.as_string()).collect()
    }

    /// Play, wait in the spotlight, and spawn Moonlight for it.
    async fn launch(launcher: Launcher) {
        launcher.play_game(source(), Rc::new(|_| {}));
        launcher.follow_game(GAME);
        TimeoutFuture::new(1_300).await;
        assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
        launcher.stream_spawned(launcher.dispatch_token());
    }

    fn teardown(container: web_sys::HtmlElement) {
        js_sys::eval("delete window.__HOMEPLAYER_BRIDGE__").unwrap();
        container.remove();
    }

    /// One test, as the stage is found by selector and the bridge's calls are
    /// recorded on the window: the parts run one after another.
    #[wasm_bindgen_test]
    async fn a_game_launch_follows_what_the_pc_says_of_its_game() {
        held_until_on_screen_and_home_returns_when_it_ends().await;
        shown_after_a_short_grace_if_the_game_never_says_it_started().await;
        backing_out_while_held_for_the_game_lets_it_go().await;
    }

    async fn held_until_on_screen_and_home_returns_when_it_ends() {
        let (launcher, container) = setup();

        // Nothing heard from game-sync: in as the stream starts, as ever.
        launch(launcher).await;
        assert!(!launcher.stream_started());
        assert_eq!(launcher.phase.get_untracked(), Phase::Committing);
        launcher.send(home_player_web::transition::Event::Back);
        TimeoutFuture::new(400).await;
        launcher.stream_ended(true);
        calls();

        // The PC says the game is starting: the stream waits behind home.
        launch(launcher).await;
        launcher.game_state(GAME, "starting");
        assert!(launcher.stream_started());
        assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
        TimeoutFuture::new(50).await;
        // The window hold is renewed, so it can't reveal the stream by itself.
        assert_eq!(calls(), vec!["holdFront true".to_string()]);
        TimeoutFuture::new(1_200).await;
        assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
        // Another game on screen, or a hand-off on the way in, changes nothing.
        launcher.game_state("gamesync:steam-500", "on_screen");
        launcher.game_state(GAME, "ended");
        launcher.game_state(GAME, "starting");
        assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
        launcher.game_state(GAME, "on_screen");
        assert_eq!(launcher.phase.get_untracked(), Phase::Committing);
        TimeoutFuture::new(900).await;
        assert_eq!(launcher.phase.get_untracked(), Phase::Content);
        assert!(calls().contains(&"reveal".to_string()));

        // The game quits: home comes forward and back up at once.
        launcher.game_state(GAME, "ended");
        assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
        TimeoutFuture::new(20).await;
        assert_eq!(calls(), vec!["bringFront".to_string()]);
        // Back on screen within the settle wait: the stream left behind is ended.
        launcher.game_state(GAME, "on_screen");
        TimeoutFuture::new(20).await;
        assert_eq!(calls(), vec!["endStream".to_string()]);
        // Moonlight's own end later changes nothing.
        launcher.stream_ended(true);
        assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
        TimeoutFuture::new(400).await;
        assert!(calls().is_empty());

        teardown(container);
    }

    async fn shown_after_a_short_grace_if_the_game_never_says_it_started() {
        let (launcher, container) = setup();
        launch(launcher).await;
        // game-sync answers, but about no game yet.
        launcher.game_state(GAME, "idle");
        assert!(launcher.stream_started());
        TimeoutFuture::new(4_000).await;
        assert_eq!(launcher.phase.get_untracked(), Phase::Holding);
        TimeoutFuture::new(1_600).await;
        assert!(matches!(launcher.phase.get_untracked(), Phase::Committing | Phase::Content));
        TimeoutFuture::new(900).await;
        // Its end, coming from Moonlight, is as it always was.
        launcher.stream_ended(true);
        TimeoutFuture::new(400).await;
        assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
        teardown(container);
    }

    async fn backing_out_while_held_for_the_game_lets_it_go() {
        let (launcher, container) = setup();
        launch(launcher).await;
        launcher.game_state(GAME, "starting");
        assert!(launcher.stream_started());
        launcher.send(home_player_web::transition::Event::Back);
        assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
        TimeoutFuture::new(1_500).await;
        // Its game coming on screen later takes nothing in.
        launcher.game_state(GAME, "on_screen");
        assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
        let seen = calls();
        assert!(seen.contains(&"stopStream".to_string()));
        assert!(!seen.contains(&"reveal".to_string()));
        teardown(container);
    }
}
