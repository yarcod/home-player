//! Matching the TV's refresh rate to a film, through `kscreen-doctor`.
//!
//! Parsing and choosing live here, free of any process, so they can be tested
//! against what the box really prints.

#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub hz: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub name: String,
    pub modes: Vec<Mode>,
    /// The id of the mode in use (marked `*`).
    pub current: Option<String>,
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_mode(token: &str) -> Option<(Mode, bool)> {
    let current = token.contains('*');
    let token = token.trim_end_matches(['*', '!']);
    let (id, rest) = token.split_once(':')?;
    let (size, hz) = rest.split_once('@')?;
    let (w, h) = size.split_once('x')?;
    Some((
        Mode { id: id.parse::<u32>().ok()?.to_string(), width: w.parse().ok()?, height: h.parse().ok()?, hz: hz.parse().ok()? },
        current,
    ))
}

/// The outputs `kscreen-doctor -o` lists, colour codes and all. Only enabled
/// outputs are returned.
pub fn parse_outputs(kscreen_doctor_output: &str) -> Vec<Output> {
    let text = strip_ansi(kscreen_doctor_output);
    let mut outputs = Vec::new();
    let mut open: Option<(Output, bool)> = None;
    let finish = |open: &mut Option<(Output, bool)>, outputs: &mut Vec<Output>| {
        if let Some((o, enabled)) = open.take() {
            if enabled {
                outputs.push(o);
            }
        }
    };
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Output:") {
            finish(&mut open, &mut outputs);
            if let Some(name) = rest.split_whitespace().nth(1) {
                open = Some((Output { name: name.to_string(), modes: vec![], current: None }, false));
            }
        } else if let Some((o, enabled)) = open.as_mut() {
            if t == "enabled" {
                *enabled = true;
            } else if let Some(modes) = t.strip_prefix("Modes:") {
                for tok in modes.split_whitespace() {
                    if let Some((m, cur)) = parse_mode(tok) {
                        if cur {
                            o.current = Some(m.id.clone());
                        }
                        o.modes.push(m);
                    }
                }
            }
        }
    }
    finish(&mut open, &mut outputs);
    outputs
}

/// The refresh rate that suits a film of this frame rate, or `None` when
/// plain 60 Hz already does (30 and 60 fps, and rates nothing is known about).
pub fn target_hz(fps: f64) -> Option<f64> {
    const TABLE: [(f64, Option<f64>); 7] = [
        (23.976, Some(23.98)),
        (24.0, Some(24.0)),
        (25.0, Some(50.0)),
        (29.97, Some(59.94)),
        (30.0, None),
        (50.0, Some(50.0)),
        (59.94, Some(59.94)),
    ];
    if (fps - 60.0).abs() < 0.02 {
        return None;
    }
    TABLE.iter().find(|(f, _)| (fps - f).abs() < 0.02).and_then(|(_, hz)| *hz)
}

/// The first mode of exactly this size and rate.
pub fn pick_mode(modes: &[Mode], width: u32, height: u32, hz: f64) -> Option<&Mode> {
    modes.iter().find(|m| m.width == width && m.height == height && (m.hz - hz).abs() < 0.005)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> String {
        let modes = "1:1920x1080@60.00*!  2:3840x2160@30.00  3:3840x2160@29.97  4:3840x2160@25.00  5:3840x2160@24.00  6:3840x2160@23.98  7:1920x1080@60.00  8:1920x1080@59.94  9:1920x1080@60.00  10:1920x1080@59.94  11:1920x1080@50.00  12:1920x1080@50.00  13:1920x1080@50.00  14:1920x1080@50.00  15:1920x1080@30.00  16:1920x1080@29.97  17:1920x1080@25.00  18:1920x1080@24.00  19:1920x1080@24.00  20:1920x1080@23.98";
        format!(
            "\u{1b}[01;32mOutput: \u{1b}[0;0m1 DP-1 458f98cb\n\t\u{1b}[32menabled\u{1b}[0;0m\n\tconnected\n\tpriority 0\n\tDisplayPort\n\treplication source:0\n\tModes:  {modes}\n\tCustom modes: None\n\tGeometry: 0,0 1920x1080\nOutput: 2 HDMI-A-1 abc\n\tdisabled\n\tModes:  1:1280x720@60.00*!\n"
        )
    }

    #[test]
    fn target_rates() {
        assert_eq!(target_hz(23.976), Some(23.98));
        assert_eq!(target_hz(24.0), Some(24.0));
        assert_eq!(target_hz(25.0), Some(50.0));
        assert_eq!(target_hz(29.97), Some(59.94));
        assert_eq!(target_hz(30.0), None);
        assert_eq!(target_hz(50.0), Some(50.0));
        assert_eq!(target_hz(59.94), Some(59.94));
        assert_eq!(target_hz(60.0), None);
        assert_eq!(target_hz(17.3), None);
    }

    #[test]
    fn parses_the_enabled_output() {
        let outs = parse_outputs(&fixture());
        assert_eq!(outs.len(), 1);
        assert_eq!(outs[0].name, "DP-1");
        assert_eq!(outs[0].current.as_deref(), Some("1"));
        assert_eq!(outs[0].modes.len(), 20);
    }

    #[test]
    fn picks_1080p_modes() {
        let outs = parse_outputs(&fixture());
        let m = &outs[0].modes;
        assert_eq!(pick_mode(m, 1920, 1080, 23.98).unwrap().id, "20");
        assert_eq!(pick_mode(m, 1920, 1080, 24.0).unwrap().id, "18");
        assert_eq!(pick_mode(m, 1920, 1080, 60.0).unwrap().id, "1");
        assert!(pick_mode(m, 1920, 1080, 48.0).is_none());
    }
}
