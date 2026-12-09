//! What the search field has asked for and what has come back, with no DOM.
//!
//! Typing schedules a query for a pause after the last key; voice fires at
//! once. Every query gets an id, and an answer for any id but the latest is
//! dropped, so a slow reply to "spi" never lands over "spider".

use crate::model::Item;

/// How long after the last key a search fires. Tune on the TV.
pub const DEBOUNCE_MS: f64 = 350.0;

/// One search to run.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub id: u64,
    pub text: String,
}

/// What Back did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackOutcome {
    /// The field had text, and now has none.
    Cleared,
    /// The field was already empty: search should close.
    Close,
}

#[derive(Debug, Clone, Default)]
pub struct SearchState {
    text: String,
    /// When the text last changed, while a query for it is still to fire.
    pending_since: Option<f64>,
    /// The latest query issued; answers for any other are stale.
    current: u64,
    local: Vec<Item>,
    wishes: Vec<Item>,
    wishes_unavailable: bool,
    local_answered: bool,
    wishes_answered: bool,
    /// What the "nothing found" line shows. It changes only when an answer
    /// arrives or the field empties, never on a keystroke, so it can't blink.
    nothing_shown: bool,
}

/// Whether `text` is enough to search for: the backend answers nothing for
/// fewer than two characters (spaces collapsed), so asking would only settle
/// a false "nothing found".
pub fn searchable(text: &str) -> bool {
    text.split_whitespace().map(|w| w.chars().count()).sum::<usize>()
        + text.split_whitespace().count().saturating_sub(1)
        >= 2
}

/// Note a wish's new state on its item.
pub fn set_wish_state(item: &mut Item, state: &str) {
    if !item.metadata.is_object() {
        item.metadata = serde_json::json!({});
    }
    item.metadata["wish_state"] = state.into();
}

fn wish_state(item: &Item) -> Option<&str> {
    item.metadata.get("wish_state").and_then(|v| v.as_str())
}

/// Whether two lists would show the same cards: the same items in the same
/// order, each wish in the same state.
pub fn same_cards(a: &[Item], b: &[Item]) -> bool {
    same_ids(a, b) && a.iter().zip(b).all(|(x, y)| wish_state(x) == wish_state(y))
}

/// Whether two result lists hold the same items in the same order. Results
/// only re-render when this is false, so nothing moves under focus.
pub fn same_ids(a: &[Item], b: &[Item]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.id == y.id)
}

impl SearchState {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn local(&self) -> &[Item] {
        &self.local
    }

    pub fn wishes(&self) -> &[Item] {
        &self.wishes
    }

    pub fn wishes_unavailable(&self) -> bool {
        self.wishes_unavailable
    }

    /// The last answers for the field found nothing at all. Held while more
    /// is typed, until a newer answer says otherwise.
    pub fn found_nothing(&self) -> bool {
        self.nothing_shown
    }

    /// The field now says `text`. A change restarts the pause; the query to
    /// fire comes back once `now_ms` is a full pause past the last change.
    pub fn type_text(&mut self, text: &str, now_ms: f64) -> Option<Query> {
        if text != self.text {
            self.text = text.to_string();
            if !searchable(text) {
                self.pending_since = None;
                self.forget_results();
            } else {
                // What is shown stays until the new answer replaces it, so
                // the results don't blink empty on every key.
                self.pending_since = Some(now_ms);
                self.invalidate();
            }
        }
        self.tick(now_ms)
    }

    /// The query due by `now_ms`, if one is.
    pub fn tick(&mut self, now_ms: f64) -> Option<Query> {
        let since = self.pending_since?;
        if now_ms - since < DEBOUNCE_MS {
            return None;
        }
        self.pending_since = None;
        Some(self.issue())
    }

    /// How long until the pending query is due, if one is pending.
    pub fn due_in(&self, now_ms: f64) -> Option<f64> {
        self.pending_since.map(|since| (since + DEBOUNCE_MS - now_ms).max(0.0))
    }

    /// What was said: the speaker has finished, so it fires at once.
    pub fn set_voice_text(&mut self, text: &str) -> Query {
        self.text = text.to_string();
        self.pending_since = None;
        if !searchable(text) {
            self.forget_results();
            return Query { id: self.current, text: String::new() };
        }
        self.invalidate();
        self.issue()
    }

    /// Take the local answer to query `query_id`. False, and dropped, if stale.
    pub fn accept_local(&mut self, query_id: u64, items: Vec<Item>) -> bool {
        if query_id != self.current || self.pending_since.is_some() {
            return false;
        }
        self.local = items;
        self.local_answered = true;
        self.settle_nothing();
        true
    }

    /// Take the wish answer to query `query_id`. False, and dropped, if stale.
    pub fn accept_wishes(&mut self, query_id: u64, items: Vec<Item>, unavailable: bool) -> bool {
        if query_id != self.current || self.pending_since.is_some() {
            return false;
        }
        self.wishes = items;
        self.wishes_unavailable = unavailable;
        self.wishes_answered = true;
        self.settle_nothing();
        true
    }

    /// A wish was sent from here: its card says so until the next answer
    /// brings the state from Seerr.
    pub fn set_wish_state(&mut self, id: &str, state: &str) {
        for item in self.wishes.iter_mut().filter(|i| i.id == id) {
            set_wish_state(item, state);
        }
    }

    /// Back clears the field; on an empty field it closes search.
    pub fn back(&mut self) -> BackOutcome {
        if self.text.is_empty() {
            return BackOutcome::Close;
        }
        self.text.clear();
        self.pending_since = None;
        self.forget_results();
        BackOutcome::Cleared
    }

    /// After an answer: hits clear the line at once; it shows once both
    /// answers are in and both are empty.
    fn settle_nothing(&mut self) {
        if !self.local.is_empty() || !self.wishes.is_empty() {
            self.nothing_shown = false;
        } else if self.local_answered && self.wishes_answered {
            self.nothing_shown = true;
        }
    }

    fn issue(&mut self) -> Query {
        self.current += 1;
        Query { id: self.current, text: self.text.trim().to_string() }
    }

    /// Anything in flight is stale, and the current text has no answers yet.
    fn invalidate(&mut self) {
        self.current += 1;
        self.local_answered = false;
        self.wishes_answered = false;
    }

    /// Anything shown belongs to the old text, and anything in flight is stale.
    fn forget_results(&mut self) {
        self.invalidate();
        self.local.clear();
        self.wishes.clear();
        self.wishes_unavailable = false;
        self.nothing_shown = false;
    }
}
