//! Which gamepads the TV sees, as player slots (P1, P2, …), so the launch
//! screen can show each pad and light it when someone presses a button on it.
//!
//! Slots are given in the order pads connect. A pad that drops off and comes
//! back (a Bluetooth pad waking) gets its old slot again while nobody else has
//! taken it, so a player keeps their number across a nap.

use std::collections::HashMap;

/// evdev event types and the hat axes (linux/input-event-codes.h).
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;

/// The pads connected, by a name that stays the same across reconnects.
#[derive(Debug, Default)]
pub struct PadSlots {
    /// Each pad connected: its slot, and how many of its nodes are read (a
    /// pad can show up as more than one).
    connected: HashMap<String, (u8, u32)>,
    /// Every pad seen, and the slot it had last.
    known: HashMap<String, u8>,
}

impl PadSlots {
    /// `id` connected: its slot.
    pub fn connect(&mut self, id: &str) -> u8 {
        if let Some((slot, nodes)) = self.connected.get_mut(id) {
            *nodes += 1;
            return *slot;
        }
        let taken = |slot: u8| self.connected.values().any(|(s, _)| *s == slot);
        let slot = match self.known.get(id) {
            Some(&slot) if !taken(slot) => slot,
            _ => (1..=u8::MAX).find(|s| !taken(*s)).unwrap_or(u8::MAX),
        };
        self.connected.insert(id.to_string(), (slot, 1));
        self.known.insert(id.to_string(), slot);
        slot
    }

    /// One of `id`'s nodes went away; the pad is gone with its last.
    pub fn disconnect(&mut self, id: &str) {
        if let Some((_, nodes)) = self.connected.get_mut(id) {
            *nodes -= 1;
            if *nodes == 0 {
                self.connected.remove(id);
            }
        }
    }

    /// The slots of the pads connected, lowest first.
    pub fn connected(&self) -> Vec<u8> {
        let mut slots: Vec<u8> = self.connected.values().map(|(s, _)| *s).collect();
        slots.sort_unstable();
        slots
    }
}

/// Whether a raw evdev event is someone pressing something on the pad: any
/// button going down, or the D-pad pushed. Sticks are left out, as a resting
/// stick drifts.
pub fn is_press(ev_type: u16, code: u16, value: i32) -> bool {
    match ev_type {
        EV_KEY => value == 1,
        EV_ABS => (code == ABS_HAT0X || code == ABS_HAT0Y) && value != 0,
        _ => false,
    }
}

/// What the web UI hears of the pads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PadEvent {
    /// The slots connected now, after one came or went.
    Connected(Vec<u8>),
    /// Someone pressed a button on this slot's pad.
    Pressed(u8),
}

impl PadEvent {
    pub fn to_json(&self) -> String {
        match self {
            PadEvent::Connected(slots) => {
                let list: Vec<String> = slots.iter().map(u8::to_string).collect();
                format!(r#"{{"kind":"connected","slots":[{}]}}"#, list.join(","))
            }
            PadEvent::Pressed(slot) => format!(r#"{{"kind":"pressed","slot":{slot}}}"#),
        }
    }
}

/// The JS that hands a pad event to the web UI's `window.__HOMEPLAYER_PAD__`.
pub fn pad_js_call(event: &PadEvent) -> String {
    format!("window.__HOMEPLAYER_PAD__ && window.__HOMEPLAYER_PAD__({});", event.to_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_follow_the_order_pads_connect_in() {
        let mut pads = PadSlots::default();
        assert_eq!(pads.connect("aa:bb"), 1);
        assert_eq!(pads.connect("cc:dd"), 2);
        assert_eq!(pads.connected(), vec![1, 2]);
    }

    #[test]
    fn a_pad_that_comes_back_keeps_its_slot() {
        let mut pads = PadSlots::default();
        pads.connect("aa:bb");
        pads.connect("cc:dd");
        pads.disconnect("aa:bb");
        assert_eq!(pads.connected(), vec![2]);
        assert_eq!(pads.connect("aa:bb"), 1);
        assert_eq!(pads.connected(), vec![1, 2]);
    }

    #[test]
    fn a_new_pad_takes_the_lowest_free_slot() {
        let mut pads = PadSlots::default();
        pads.connect("aa:bb");
        pads.connect("cc:dd");
        pads.disconnect("aa:bb");
        assert_eq!(pads.connect("ee:ff"), 1);
        // The first pad back finds its slot taken, and takes the next free one.
        assert_eq!(pads.connect("aa:bb"), 3);
    }

    #[test]
    fn a_pad_read_on_two_nodes_is_one_pad_until_both_go() {
        let mut pads = PadSlots::default();
        assert_eq!(pads.connect("aa:bb"), 1);
        assert_eq!(pads.connect("aa:bb"), 1);
        pads.disconnect("aa:bb");
        assert_eq!(pads.connected(), vec![1]);
        pads.disconnect("aa:bb");
        assert_eq!(pads.connected(), Vec::<u8>::new());
        pads.disconnect("never-seen");
    }

    #[test]
    fn buttons_and_the_dpad_are_presses_but_not_releases_or_sticks() {
        assert!(is_press(0x01, 0x130, 1));
        assert!(is_press(0x01, 0x13a, 1), "Start counts");
        assert!(!is_press(0x01, 0x130, 0), "release");
        assert!(!is_press(0x01, 0x130, 2), "repeat");
        assert!(is_press(0x03, 0x10, -1));
        assert!(is_press(0x03, 0x11, 1));
        assert!(!is_press(0x03, 0x11, 0), "the D-pad back in the middle");
        assert!(!is_press(0x03, 0x00, 30000), "a stick");
        assert!(!is_press(0x00, 0x00, 0), "a sync report");
    }

    #[test]
    fn pad_events_reach_the_exact_global() {
        assert_eq!(
            pad_js_call(&PadEvent::Connected(vec![1, 3])),
            r#"window.__HOMEPLAYER_PAD__ && window.__HOMEPLAYER_PAD__({"kind":"connected","slots":[1,3]});"#
        );
        assert_eq!(PadEvent::Connected(vec![]).to_json(), r#"{"kind":"connected","slots":[]}"#);
        assert_eq!(PadEvent::Pressed(2).to_json(), r#"{"kind":"pressed","slot":2}"#);
    }
}
