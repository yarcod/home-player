//! When the TV should come on, and what a press of the remote's Power key
//! means. Pure state with the time handed in, so it is testable without a
//! remote, a TV or a box going to sleep.
//!
//! The kernel cannot say what woke the box: a remote key, Wake-on-LAN and the
//! night timer all look the same. What does tell them apart is a person
//! pressing something. So the box never turns the TV on by itself on a wake;
//! it marks the TV as off, and the first key a person presses while it is off
//! asks for it. That covers the key that woke the box (delivered once the box
//! is up), and someone sitting down an hour into a Wake-on-LAN or night-update
//! wake, with no time window to get wrong. Where the TV can say (over CEC)
//! that it is already on, it is not asked; a tap of Power wakes a TV in
//! standby rather than putting the box to sleep.
//!
//! The TV and the box are meant to feel like one thing, so while the TV is off
//! the remote's keys stop here: they bring the TV on and do nothing else. A TV
//! that cannot be reached gives them back, or a broken link would kill the
//! remote too.

use std::time::{Duration, Instant};

use crate::input::RemoteKey;

/// How long to hold Power for the power menu instead of sleep. The same as
/// the web UI's hold-Select, so one hold means the same on every key; a tap
/// on a remote is well under it, and a person holding for the menu sees it
/// come up while still holding.
pub const LONG_PRESS: Duration = Duration::from_millis(500);

/// After asking for the TV and failing, how long before a key asks again.
/// Every key would otherwise be another request to a TV that is not answering.
pub const TV_RETRY_AFTER: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tv {
    /// Off, as far as the box knows: the next key a person presses asks for it.
    Dark,
    /// Asked to come on; not answered yet.
    Asking,
    /// On, or never ours to turn on.
    Lit,
}

/// How asking for the TV went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TvAnswer {
    On,
    Failed,
    /// No TV is set up; there is nothing to ask for.
    NoTv,
}

#[derive(Debug, Clone)]
pub struct TvWake {
    tv: Tv,
    retry_at: Option<Instant>,
}

impl Default for TvWake {
    fn default() -> Self {
        Self::new()
    }
}

impl TvWake {
    /// At start the box does not know; a boot is often a night update's, so
    /// assume off. Asking a TV that is already on changes nothing.
    pub fn new() -> Self {
        TvWake { tv: Tv::Dark, retry_at: None }
    }

    /// The box woke, or the box turned the TV off.
    pub fn went_dark(&mut self) {
        self.tv = Tv::Dark;
        self.retry_at = None;
    }

    /// Whether the TV is off as far as the box knows, or on its way on.
    pub fn is_dark(&self) -> bool {
        self.tv != Tv::Lit
    }

    /// Whether the remote's keys stop at the box for now: the TV is off or on
    /// its way, and the last attempt to reach it did not fail.
    pub fn holds_keys(&self) -> bool {
        self.tv != Tv::Lit && self.retry_at.is_none()
    }

    /// A person pressed a key at `now`: whether to ask for the TV.
    pub fn person(&mut self, now: Instant) -> bool {
        if self.tv != Tv::Dark || self.retry_at.is_some_and(|at| now < at) {
            return false;
        }
        self.tv = Tv::Asking;
        true
    }

    /// Asking for the TV whatever the box believed: a tap of Power found it
    /// in standby.
    pub fn ask(&mut self) {
        self.tv = Tv::Asking;
        self.retry_at = None;
    }

    pub fn answered(&mut self, answer: TvAnswer, now: Instant) {
        if self.tv != Tv::Asking {
            // The box went dark again meanwhile; that is the newer news.
            return;
        }
        match answer {
            TvAnswer::On | TvAnswer::NoTv => self.tv = Tv::Lit,
            TvAnswer::Failed => {
                self.tv = Tv::Dark;
                self.retry_at = Some(now + TV_RETRY_AFTER);
            }
        }
    }
}

/// What the TV says about itself over CEC (`GET /home-assistant/tv`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TvState {
    On,
    Standby,
    /// No CEC, no answer in time, or an answer that does not read.
    Unknown,
}

impl TvState {
    /// From the backend's `{"power": ...}` body.
    pub fn from_body(body: &str) -> TvState {
        let power = serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| v.get("power").and_then(|p| p.as_str()).map(str::to_owned));
        match power.as_deref() {
            Some("on") => TvState::On,
            Some("standby") => TvState::Standby,
            _ => TvState::Unknown,
        }
    }

    /// Whether a person showing up should ask for the TV. Unknown asks: a TV
    /// that is already on ignores being asked.
    pub fn needs_on(self) -> bool {
        self != TvState::On
    }
}

/// Whether a key does its own job while the box is where `tv` says. With the
/// TV off, Power stays: it decides for itself what a press means to a dark
/// TV. While the TV is on its way, Power waits too: whoever presses then
/// cannot see a picture yet, and a tap would put the box straight back to
/// sleep.
pub fn key_acts(tv: &TvWake, key: RemoteKey) -> bool {
    !tv.holds_keys() || (key == RemoteKey::Power && tv.tv != Tv::Asking)
}

/// Look at the TV until it says it is on, at most `looks` times with `pause`
/// between them. A TV takes seconds to show a picture after it has taken the
/// request; until it does, a key would move around a screen nobody can see.
pub fn wait_for_tv_on(mut state: impl FnMut() -> TvState, mut pause: impl FnMut(), looks: u32) {
    for look in 1..=looks {
        if state() == TvState::On {
            return;
        }
        if look < looks {
            pause();
        }
    }
}

/// How long the TV needs from the request to a picture. The Philips answers
/// "on" over CEC within a fraction of a second of being asked, about 12 s
/// before it shows anything; until then the remote's keys stay held.
pub const TV_PICTURE_AFTER: Duration = Duration::from_secs(12);

/// How much longer to hold the keys, `since_asked` after asking for the TV.
pub fn picture_wait(since_asked: Duration) -> Duration {
    TV_PICTURE_AFTER.saturating_sub(since_asked)
}

/// What a tap of Power does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tap {
    /// The TV is in standby: to the person tapping, Power means "on".
    WakeTv,
    /// The TV off and the box to sleep. Also when the state is unknown, so a
    /// TV that cannot be asked still lets Power put the box to sleep.
    Sleep,
}

pub fn tap_action(state: TvState) -> Tap {
    match state {
        TvState::Standby => Tap::WakeTv,
        TvState::On | TvState::Unknown => Tap::Sleep,
    }
}

/// What a tap of Power that would put the box to sleep does instead, in the
/// evening: offer Godnatt first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepTap {
    /// The TV off and the box to sleep, as always.
    Sleep,
    /// Show the "Godnatt?" prompt.
    AskGoodnight,
    /// The prompt is up: this tap chooses the focused button.
    Choose,
}

/// `in_window` is the backend's word on the evening window; None when it
/// could not say (unreachable, unconfigured), and then Power sleeps as ever.
/// `overlay_ready` is whether the overlay window exists and its page can show
/// the prompt: without it, asking would leave Power doing nothing at all.
pub fn sleep_tap(in_window: Option<bool>, goodnight_open: bool, overlay_ready: bool) -> SleepTap {
    if goodnight_open {
        return SleepTap::Choose;
    }
    match in_window {
        Some(true) if overlay_ready => SleepTap::AskGoodnight,
        _ => SleepTap::Sleep,
    }
}

/// What the overlay's page said when a second tap chose for it: `clicked` (a
/// button of the prompt took it) or `busy` (a choice is already under way).
/// Anything else, or no answer in time, means no prompt is there to choose:
/// a page not loaded, panicked or reloading. Then the tap must still sleep.
pub fn choose_falls_through(answer: Option<&str>) -> bool {
    !matches!(answer.map(str::trim), Some("\"clicked\"") | Some("\"busy\""))
}

/// `in_window` from the backend's `GET /home/evening` body; None when it does
/// not read.
pub fn evening_in_window(body: &str) -> Option<bool> {
    serde_json::from_str::<serde_json::Value>(body).ok()?.get("in_window")?.as_bool()
}

/// What a press of Power came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerPress {
    /// A tap: the TV off and the box to sleep.
    Short,
    /// Held: the power menu.
    Long,
}

/// Press and release of the Power key, told apart by how long it was held.
/// The long press is reported while the key is still down (`held`, from a
/// timer), or on release if the timer was late.
#[derive(Debug, Clone, Default)]
pub struct PowerButton {
    down: Option<(u64, Instant)>,
    presses: u64,
}

impl PowerButton {
    pub fn new() -> Self {
        Self::default()
    }

    /// Power went down at `now`. Returns the press's id for `held`.
    pub fn press(&mut self, now: Instant) -> u64 {
        self.presses += 1;
        self.down = Some((self.presses, now));
        self.presses
    }

    /// Power came up at `now`. None when the press was already reported held,
    /// or was never tracked (a press that only woke the TV).
    pub fn release(&mut self, now: Instant) -> Option<PowerPress> {
        let (_, at) = self.down.take()?;
        Some(if now.duration_since(at) >= LONG_PRESS { PowerPress::Long } else { PowerPress::Short })
    }

    /// The timer for press `id` ran out at `now`: Long if that press is still
    /// down and has been for LONG_PRESS.
    pub fn held(&mut self, id: u64, now: Instant) -> Option<PowerPress> {
        match self.down {
            Some((down_id, at)) if down_id == id && now.duration_since(at) >= LONG_PRESS => {
                self.down = None;
                Some(PowerPress::Long)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_tvs_state_from_the_backend() {
        assert_eq!(TvState::from_body(r#"{"power":"on","via":"cec"}"#), TvState::On);
        assert_eq!(TvState::from_body(r#"{"power":"standby","via":"cec"}"#), TvState::Standby);
        assert_eq!(TvState::from_body(r#"{"power":"unknown","via":"cec"}"#), TvState::Unknown);
        assert_eq!(TvState::from_body(r#"{"power":"warming"}"#), TvState::Unknown);
        assert_eq!(TvState::from_body("<html>"), TvState::Unknown);
        assert_eq!(TvState::from_body(""), TvState::Unknown);
    }

    #[test]
    fn a_tv_already_on_is_not_asked() {
        assert!(!TvState::On.needs_on());
        assert!(TvState::Standby.needs_on());
        assert!(TvState::Unknown.needs_on());
    }

    #[test]
    fn a_tap_wakes_a_tv_in_standby_and_otherwise_sleeps() {
        assert_eq!(tap_action(TvState::Standby), Tap::WakeTv);
        assert_eq!(tap_action(TvState::On), Tap::Sleep);
        assert_eq!(tap_action(TvState::Unknown), Tap::Sleep);
    }

    #[test]
    fn sleep_tap_asks_only_in_window() {
        assert_eq!(sleep_tap(Some(true), false, true), SleepTap::AskGoodnight);
        assert_eq!(sleep_tap(Some(false), false, true), SleepTap::Sleep);
    }

    #[test]
    fn sleep_tap_unreachable_backend_sleeps() {
        assert_eq!(sleep_tap(None, false, true), SleepTap::Sleep);
    }

    #[test]
    fn second_tap_chooses_focused() {
        assert_eq!(sleep_tap(Some(true), true, true), SleepTap::Choose);
        assert_eq!(sleep_tap(None, true, true), SleepTap::Choose);
        assert_eq!(sleep_tap(Some(false), true, true), SleepTap::Choose);
    }

    #[test]
    fn sleep_tap_without_an_overlay_to_ask_in_sleeps() {
        assert_eq!(sleep_tap(Some(true), false, false), SleepTap::Sleep);
    }

    #[test]
    fn a_second_tap_with_no_prompt_to_choose_still_sleeps() {
        assert!(!choose_falls_through(Some(r#""clicked""#)));
        assert!(!choose_falls_through(Some(r#""busy""#)), "a choice under way is left alone");
        assert!(choose_falls_through(Some(r#""none""#)));
        assert!(choose_falls_through(Some("null")), "a page with no prompt");
        assert!(choose_falls_through(None), "no answer in time");
    }

    #[test]
    fn the_evening_window_from_the_backend() {
        assert_eq!(evening_in_window(r#"{"in_window":true,"following":true}"#), Some(true));
        assert_eq!(evening_in_window(r#"{"in_window":false}"#), Some(false));
        assert_eq!(evening_in_window(r#"{"following":true}"#), None);
        assert_eq!(evening_in_window("<html>"), None);
    }

    #[test]
    fn a_tap_can_ask_for_a_tv_the_box_thought_was_on() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        tv.person(t);
        tv.answered(TvAnswer::On, t);
        tv.ask();
        assert!(tv.is_dark());
        tv.answered(TvAnswer::On, t);
        assert!(!tv.is_dark());
    }

    #[test]
    fn a_tap_is_short() {
        let (mut b, t) = (PowerButton::new(), Instant::now());
        b.press(t);
        assert_eq!(b.release(t + ms(150)), Some(PowerPress::Short));
    }

    #[test]
    fn holding_brings_the_menu_while_still_held() {
        let (mut b, t) = (PowerButton::new(), Instant::now());
        let id = b.press(t);
        assert_eq!(b.held(id, t + LONG_PRESS), Some(PowerPress::Long));
        // Letting go afterwards must not also put the box to sleep.
        assert_eq!(b.release(t + ms(900)), None);
    }

    #[test]
    fn a_late_timer_still_makes_a_long_press_long() {
        let (mut b, t) = (PowerButton::new(), Instant::now());
        let id = b.press(t);
        assert_eq!(b.release(t + ms(700)), Some(PowerPress::Long));
        assert_eq!(b.held(id, t + ms(710)), None);
    }

    #[test]
    fn an_early_timer_waits() {
        let (mut b, t) = (PowerButton::new(), Instant::now());
        let id = b.press(t);
        assert_eq!(b.held(id, t + ms(100)), None);
        assert_eq!(b.release(t + ms(200)), Some(PowerPress::Short));
    }

    #[test]
    fn an_old_timer_does_not_cut_a_new_press_short() {
        let (mut b, t) = (PowerButton::new(), Instant::now());
        let first = b.press(t);
        b.release(t + ms(100));
        b.press(t + ms(450));
        assert_eq!(b.held(first, t + LONG_PRESS), None);
        assert_eq!(b.release(t + ms(600)), Some(PowerPress::Short));
    }

    #[test]
    fn a_release_without_a_press_is_nothing() {
        assert_eq!(PowerButton::new().release(Instant::now()), None);
    }

    #[test]
    fn a_wake_leaves_the_tv_off_until_a_person_presses_something() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        tv.answered(TvAnswer::On, t);
        tv.went_dark();
        assert!(tv.is_dark());
        assert!(tv.person(t));
        assert!(tv.is_dark(), "still on its way");
        tv.answered(TvAnswer::On, t);
        assert!(!tv.is_dark());
    }

    #[test]
    fn only_the_first_press_asks() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        assert!(tv.person(t));
        assert!(!tv.person(t + ms(100)), "already asking");
        tv.answered(TvAnswer::On, t);
        assert!(!tv.person(t + ms(200)), "already on");
    }

    #[test]
    fn a_failed_ask_is_retried_but_not_on_every_key() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        assert!(tv.person(t));
        tv.answered(TvAnswer::Failed, t);
        assert!(tv.is_dark());
        assert!(!tv.person(t + ms(1000)));
        assert!(tv.person(t + TV_RETRY_AFTER));
    }

    #[test]
    fn a_wake_after_a_failure_asks_straight_away() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        tv.person(t);
        tv.answered(TvAnswer::Failed, t);
        tv.went_dark();
        assert!(tv.person(t + ms(10)));
    }

    #[test]
    fn no_tv_set_up_stops_asking() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        tv.person(t);
        tv.answered(TvAnswer::NoTv, t);
        assert!(!tv.is_dark());
        assert!(!tv.person(t + TV_RETRY_AFTER));
    }

    #[test]
    fn an_answer_from_before_the_box_slept_is_stale() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        tv.person(t);
        tv.went_dark();
        tv.answered(TvAnswer::On, t);
        assert!(tv.is_dark());
    }

    #[test]
    fn keys_stop_at_the_box_while_the_tv_is_off() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        assert!(tv.holds_keys());
        tv.person(t);
        assert!(tv.holds_keys(), "still on its way");
        tv.answered(TvAnswer::On, t);
        assert!(!tv.holds_keys());
        tv.went_dark();
        assert!(tv.holds_keys());
    }

    #[test]
    fn a_tv_that_cannot_be_reached_gives_the_keys_back() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        tv.person(t);
        tv.answered(TvAnswer::Failed, t);
        assert!(!tv.holds_keys(), "the remote must not die with the TV link");
        tv.person(t + TV_RETRY_AFTER);
        assert!(!tv.holds_keys(), "nor while asking again");
    }

    #[test]
    fn no_tv_set_up_holds_no_keys() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        tv.person(t);
        tv.answered(TvAnswer::NoTv, t);
        assert!(!tv.holds_keys());
    }

    #[test]
    fn with_the_tv_off_only_power_still_means_something() {
        let dark = TvWake::new();
        assert!(!key_acts(&dark, RemoteKey::Home));
        assert!(!key_acts(&dark, RemoteKey::Menu));
        assert!(!key_acts(&dark, RemoteKey::VolumeUp));
        assert!(!key_acts(&dark, RemoteKey::RightClick));
        assert!(key_acts(&dark, RemoteKey::Power), "a tap wakes a TV in standby");
        let mut lit = TvWake::new();
        lit.ask();
        lit.answered(TvAnswer::On, Instant::now());
        assert!(key_acts(&lit, RemoteKey::Home));
        assert!(key_acts(&lit, RemoteKey::Power));
    }

    #[test]
    fn power_waits_while_the_tv_is_on_its_way() {
        // Someone who cannot see a picture yet presses again; that press
        // must not put the box straight back to sleep.
        let (mut tv, t) = (TvWake::new(), Instant::now());
        tv.person(t);
        assert!(!key_acts(&tv, RemoteKey::Power));
        assert!(!key_acts(&tv, RemoteKey::Home));
        tv.answered(TvAnswer::On, t);
        assert!(key_acts(&tv, RemoteKey::Power));

        let mut tapped = TvWake::new();
        tapped.ask();
        assert!(!key_acts(&tapped, RemoteKey::Power), "also when a tap asked");
    }

    #[test]
    fn power_still_works_while_asking_a_tv_that_failed_before() {
        let (mut tv, t) = (TvWake::new(), Instant::now());
        tv.person(t);
        tv.answered(TvAnswer::Failed, t);
        tv.person(t + TV_RETRY_AFTER);
        assert!(key_acts(&tv, RemoteKey::Power), "the remote must not die with the TV link");
    }

    #[test]
    fn the_picture_is_waited_for_from_the_request() {
        assert_eq!(picture_wait(Duration::ZERO), TV_PICTURE_AFTER);
        assert_eq!(picture_wait(Duration::from_secs(5)), TV_PICTURE_AFTER - Duration::from_secs(5));
        assert_eq!(picture_wait(TV_PICTURE_AFTER + Duration::from_secs(3)), Duration::ZERO);
    }

    #[test]
    fn waiting_for_the_picture_stops_when_the_tv_says_on() {
        let mut answers = vec![TvState::On, TvState::Unknown, TvState::Standby];
        let mut sleeps = 0;
        wait_for_tv_on(|| answers.pop().unwrap(), || sleeps += 1, 10);
        assert_eq!(sleeps, 2);
        assert!(answers.is_empty());
    }

    #[test]
    fn waiting_for_the_picture_gives_up() {
        let (mut asked, mut sleeps) = (0, 0);
        wait_for_tv_on(
            || {
                asked += 1;
                TvState::Standby
            },
            || sleeps += 1,
            3,
        );
        assert_eq!(asked, 3);
        assert_eq!(sleeps, 2, "no pause after the last look");
    }
}
