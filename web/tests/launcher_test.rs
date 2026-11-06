use home_player_web::components::details_page::{Opening, PlayFrom};
use home_player_web::launcher::{Launcher, Source};
use home_player_web::model::Item;
use home_player_web::transition::Phase;
use leptos::*;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn film() -> Item {
    serde_json::from_str(r#"{"id":"jellyfin:movie:m","title":"M","type":"movie","action":{"type":"url","value":"/play/jellyfin/m"}}"#).unwrap()
}

#[wasm_bindgen_test]
fn a_player_error_fails_the_launch_at_once() {
    let playing = create_rw_signal(None::<String>);
    let details = create_rw_signal(None::<Opening>);
    let launcher = Launcher::new(playing, details);
    launcher.play_film(&film(), PlayFrom::Resume, Source::default());
    assert_eq!(launcher.phase.get_untracked(), Phase::Lifting);
    assert_eq!(playing.get_untracked().as_deref(), Some("/play/jellyfin/m"));

    launcher.player_failed("Playback negotiation failed".into());
    assert!(matches!(launcher.phase.get_untracked(), Phase::Failed(_)));
    // The load is abandoned and the reason shown under the picture.
    assert_eq!(playing.get_untracked(), None);
    assert!(launcher.note.get_untracked().map(|n| n.error).unwrap_or(false));
}

#[wasm_bindgen_test]
fn closing_the_held_player_abandons_the_launch() {
    let playing = create_rw_signal(None::<String>);
    let details = create_rw_signal(None::<Opening>);
    let launcher = Launcher::new(playing, details);
    launcher.play_film(&film(), PlayFrom::Start, Source::default());
    launcher.player_closed();
    assert_eq!(launcher.phase.get_untracked(), Phase::Idle);
    assert_eq!(playing.get_untracked(), None);
}
