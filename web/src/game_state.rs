//! What the gaming PC says the streamed game is doing, and what the launch
//! makes of it.
//!
//! The backend follows game-sync while a game streams and sends each change as
//! `{"type": "game_state", "item_id", "phase"}`: `starting`, `on_screen`,
//! `ended`, or `idle` (game-sync answers, but not about this game).
//!
//! A game's launch holds the homescreen in front past Moonlight's start until
//! the game itself is on screen, so Steam's own screens are never seen. That
//! needs game-sync to be heard from; without it the stream is revealed as it
//! starts, as before. The rule, when Moonlight's stream starts:
//! - nothing heard about this game: reveal now (no game-sync, or an old one);
//! - already `on_screen` (a game resumed): reveal now;
//! - `starting` heard: hold until `on_screen`, at most `ON_SCREEN_LIMIT_MS`;
//! - only `idle` or `ended` heard (game-sync is there, the game's start not yet
//!   seen): hold `STARTING_GRACE_MS` for a `starting`, which then holds as above.
//!
//! Once the stream is revealed, `ended` brings home back at once, before
//! Moonlight has wound down. A game seen back on screen after that (a hand-off
//! game-sync's settle wait would have bridged) ends the stream, so nothing is
//! left playing unseen behind the homescreen.

use serde::Deserialize;
use std::cell::RefCell;
use std::collections::HashMap;

/// At most this long after the stream started, the stream is revealed anyway.
pub const ON_SCREEN_LIMIT_MS: u32 = 60_000;
/// How long to wait for a game's `starting` when game-sync has answered but not
/// yet about this game: the poll may trail Moonlight's start a little.
pub const STARTING_GRACE_MS: u32 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GameState {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub item_id: String,
    pub phase: String,
}

/// Parses a `/ws` message as a `game_state`; `None` for anything else.
pub fn parse_game_state(text: &str) -> Option<GameState> {
    let msg: GameState = serde_json::from_str(text).ok()?;
    (msg.msg_type == "game_state").then_some(msg)
}

thread_local! {
    /// The last phase heard for each game, so a launch can start from what
    /// was said before Play (a game's page claims, and so is followed, first).
    static LAST: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

pub fn remember(msg: &GameState) {
    LAST.with(|l| l.borrow_mut().insert(msg.item_id.clone(), msg.phase.clone()));
}

pub fn last_heard(item_id: &str) -> Option<String> {
    LAST.with(|l| l.borrow().get(item_id).cloned())
}

/// What the launch should do on hearing a phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    Nothing,
    /// The game is on screen: reveal the held stream.
    Reveal,
    /// The game quit: home comes back at once.
    Return,
    /// The game came back after home did: end the stream behind it.
    EndStream,
}

/// One game launch's view of its game, from Play until its stream ends.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Follow {
    pub item_id: String,
    phase: Option<String>,
    starting: bool,
    /// Moonlight's stream started and is held for the game.
    waiting: bool,
    /// The stream was revealed.
    live: bool,
    /// Home came back on `ended`.
    returned: bool,
    ended_stream: bool,
}

impl Follow {
    /// `last` is what was last heard about the game before Play, if anything.
    pub fn new(item_id: &str, last: Option<&str>) -> Self {
        let mut follow = Self { item_id: item_id.to_string(), ..Default::default() };
        if let Some(phase) = last {
            follow.hear(phase);
        }
        follow
    }

    /// Moonlight's stream started: how long, at most, to keep holding it for
    /// the game, or `None` to reveal it now.
    pub fn stream_started(&mut self) -> Option<u32> {
        let limit = match self.phase.as_deref() {
            None | Some("on_screen") => None,
            _ if self.starting => Some(ON_SCREEN_LIMIT_MS),
            _ => Some(STARTING_GRACE_MS),
        };
        self.waiting = limit.is_some();
        limit
    }

    /// Whether the stream, held `waited_ms` since it started, has waited long enough.
    pub fn due(&self, waited_ms: u32) -> bool {
        let limit = if self.starting { ON_SCREEN_LIMIT_MS } else { STARTING_GRACE_MS };
        self.waiting && waited_ms >= limit
    }

    /// Still holding the stream for the game.
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// The stream is on screen.
    pub fn revealed(&mut self) {
        self.waiting = false;
        self.live = true;
    }

    pub fn hear(&mut self, phase: &str) -> Heard {
        self.phase = Some(phase.to_string());
        match phase {
            "starting" => {
                self.starting = true;
                Heard::Nothing
            }
            "on_screen" if self.waiting => Heard::Reveal,
            "on_screen" if self.returned && !self.ended_stream => {
                self.ended_stream = true;
                Heard::EndStream
            }
            "ended" if self.live && !self.returned => {
                self.returned = true;
                Heard::Return
            }
            _ => Heard::Nothing,
        }
    }
}
