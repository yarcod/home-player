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

use std::time::{Duration, Instant};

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
}
