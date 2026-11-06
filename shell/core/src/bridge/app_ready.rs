//! What `android-launch` says about the app it started.

/// An Android app's launch, as told to the web UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    /// The app has drawn its first frame, so revealing it shows the app.
    Ready,
    /// It never came up. The reason is the launcher's own word for it.
    Failed(String),
}

/// Read the launcher's one line: `ready` or `ok` once the app is up, or
/// `failed <reason>`. Anything else, or nothing at all, is a failure, unless the
/// launcher still exited cleanly.
pub fn parse_reply(stdout: &str, exit: Option<i32>) -> AppEvent {
    let line = stdout.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    match line {
        "ready" | "ok" => AppEvent::Ready,
        "" => AppEvent::Failed("no reply".into()),
        _ => match line.strip_prefix("failed") {
            Some("") => AppEvent::Failed("no reason".into()),
            Some(reason) if reason.starts_with(char::is_whitespace) => {
                AppEvent::Failed(reason.trim().into())
            }
            _ if exit == Some(0) => AppEvent::Ready,
            _ => AppEvent::Failed(line.into()),
        },
    }
}

/// The call that hands an event to the web UI, naming the launch it answers
/// (the `exec` value it was started with), so a late answer for an app backed
/// out of can't be taken for the next one's.
pub fn app_js_call(ev: &AppEvent, launch: &str) -> String {
    let payload = match ev {
        AppEvent::Ready => serde_json::json!({ "event": "ready", "launch": launch }),
        AppEvent::Failed(reason) => serde_json::json!({ "event": "failed", "launch": launch, "reason": reason }),
    };
    format!("window.__HOMEPLAYER_APP__ && window.__HOMEPLAYER_APP__({payload})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_parsing() {
        assert_eq!(parse_reply("ready\n", Some(0)), AppEvent::Ready);
        assert_eq!(parse_reply("ok\n", Some(0)), AppEvent::Ready);
        assert_eq!(
            parse_reply("failed not-installed\n", Some(1)),
            AppEvent::Failed("not-installed".into())
        );
        assert_eq!(parse_reply("failed\n", Some(1)), AppEvent::Failed("no reason".into()));
        // Only "failed" as a word is the launcher's failure.
        assert_eq!(parse_reply("failedfoo\n", Some(1)), AppEvent::Failed("failedfoo".into()));
        assert_eq!(parse_reply("", Some(1)), AppEvent::Failed("no reply".into()));
        assert_eq!(parse_reply("", None), AppEvent::Failed("no reply".into()));
    }

    #[test]
    fn app_js_call_shapes() {
        const SVT: &str = "android-launch se.svt.android.svtplay";
        assert_eq!(
            app_js_call(&AppEvent::Ready, SVT),
            r#"window.__HOMEPLAYER_APP__ && window.__HOMEPLAYER_APP__({"event":"ready","launch":"android-launch se.svt.android.svtplay"})"#
        );
        assert_eq!(
            app_js_call(&AppEvent::Failed("boot-timeout".into()), SVT),
            r#"window.__HOMEPLAYER_APP__ && window.__HOMEPLAYER_APP__({"event":"failed","launch":"android-launch se.svt.android.svtplay","reason":"boot-timeout"})"#
        );
        // Whatever the launcher said, it stays a string.
        assert!(app_js_call(&AppEvent::Failed(r#"a"b</script>"#.into()), SVT)
            .contains(r#""reason":"a\"b</script>""#));
    }
}
