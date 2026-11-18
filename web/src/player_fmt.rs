//! Pure helpers for the player capsule: clock text and cleaned subtitle cues.

/// One run of cue text; italics come from `<i>` tags.
#[derive(Debug, Clone, PartialEq)]
pub struct CueSpan {
    pub text: String,
    pub italic: bool,
}

fn hms(total: u64) -> String {
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Elapsed time as `H:MM:SS` / `M:SS`, rounded down. `None` if not finite or negative.
pub fn format_clock(secs: f64) -> Option<String> {
    if !secs.is_finite() || secs < 0.0 {
        return None;
    }
    Some(hms(secs.floor() as u64))
}

/// Time left as `−H:MM:SS`, rounded up so it never reads −0:00 mid-film.
pub fn format_remaining(position: f64, duration: f64) -> Option<String> {
    if !position.is_finite() || !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let left = (duration - position).max(0.0).ceil() as u64;
    Some(format!("\u{2212}{}", hms(left)))
}

/// Wall-clock time the film ends, `HH:MM`, wrapping past midnight.
pub fn ends_at(minutes_of_day: f64, remaining_s: f64) -> Option<String> {
    if !minutes_of_day.is_finite() || !remaining_s.is_finite() {
        return None;
    }
    let total = (minutes_of_day + remaining_s / 60.0).floor() as i64;
    let total = total.rem_euclid(1440);
    Some(format!("{:02}:{:02}", total / 60, total % 60))
}

/// Local time of day in minutes, from the browser clock.
pub fn now_minutes_of_day() -> f64 {
    let d = js_sys::Date::new_0();
    d.get_hours() as f64 * 60.0 + d.get_minutes() as f64
}

fn decode(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn push(spans: &mut Vec<CueSpan>, text: &str, italic: bool) {
    if text.is_empty() {
        return;
    }
    match spans.last_mut() {
        Some(last) if last.italic == italic => last.text.push_str(text),
        _ => spans.push(CueSpan { text: text.to_string(), italic }),
    }
}

/// Split a raw cue into lines of spans: tags other than `<i>` are dropped,
/// entities decoded, adjacent same-style runs merged.
pub fn cue_lines(raw: &str) -> Vec<Vec<CueSpan>> {
    let mut italic = false;
    raw.lines()
        .map(|line| {
            let mut spans = Vec::new();
            let mut rest = line;
            while let Some(open) = rest.find('<') {
                let Some(close) = rest[open..].find('>') else { break };
                push(&mut spans, &decode(&rest[..open]), italic);
                match rest[open + 1..open + close].trim() {
                    "i" => italic = true,
                    "/i" => italic = false,
                    _ => {}
                }
                rest = &rest[open + close + 1..];
            }
            push(&mut spans, &decode(rest), italic);
            spans
        })
        .collect()
}

/// How far a run of seeks has moved the film, as the seek strip labels it:
/// "+30 s", "−10 s" (U+2212), "+1 min 20 s", "+2 min". Whole seconds; no change
/// reads "0 s".
pub fn format_seek_delta(delta: f64) -> String {
    let secs = delta.round() as i64;
    if secs == 0 {
        return "0 s".to_string();
    }
    let sign = if secs > 0 { "+" } else { "\u{2212}" };
    let (min, s) = (secs.abs() / 60, secs.abs() % 60);
    match (min, s) {
        (0, s) => format!("{sign}{s} s"),
        (m, 0) => format!("{sign}{m} min"),
        (m, s) => format!("{sign}{m} min {s} s"),
    }
}
