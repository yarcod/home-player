//! Watch a Moonlight process for the life of its stream.

use std::io::{BufRead, BufReader, Read};
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use home_player_shell_core::bridge::stream::{line_means_started, StreamEvent};

static LIVE: AtomicBool = AtomicBool::new(false);
static LISTENER: OnceLock<Box<dyn Fn(StreamEvent) + Send + Sync>> = OnceLock::new();
/// The stream being watched: its number and its process. Only the current one
/// may say it started or ended; one stopped or replaced says nothing more.
static CURRENT: Mutex<Option<(u64, Arc<Mutex<Child>>)>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);
/// How often the watcher looks whether the process has exited. Polled rather
/// than waited on, so `stop` can take the process to kill it meanwhile.
const EXIT_POLL: Duration = Duration::from_millis(100);

/// Whether a stream is on screen. Input must not reach the hidden UI meanwhile:
/// a press meant for the game could launch something behind it. Until the first
/// video arrives the kiosk is still in front, showing the launch, and keeps the
/// remote so Back can still leave it.
pub fn is_live() -> bool {
    LIVE.load(Ordering::SeqCst)
}

pub fn set_listener(listener: impl Fn(StreamEvent) + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(listener));
}

fn emit(event: StreamEvent) {
    if let Some(listener) = LISTENER.get() {
        listener(event);
    }
}

fn is_current(id: u64) -> bool {
    CURRENT.lock().unwrap().as_ref().is_some_and(|(current, _)| *current == id)
}

fn scan_output(pipe: impl Read + Send + 'static, id: u64, started: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            // Moonlight keeps no log of its own on Linux. The shell's stderr is
            // its unit's journal, so this is the only record of what a stream
            // saw (gamepads found, decoder chosen, why it quit).
            eprintln!("moonlight: {line}");
            if line_means_started(&line) && is_current(id) && !started.swap(true, Ordering::SeqCst) {
                LIVE.store(true, Ordering::SeqCst);
                emit(StreamEvent::Started);
            }
        }
    });
}

pub fn watch(mut child: Child) {
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    let started = Arc::new(AtomicBool::new(false));
    if let Some(out) = child.stdout.take() {
        scan_output(out, id, started.clone());
    }
    if let Some(err) = child.stderr.take() {
        scan_output(err, id, started.clone());
    }
    let child = Arc::new(Mutex::new(child));
    // A stream replaced (another game started over one still running) says
    // nothing more, so it can't hold the remote either: the new one isn't up yet.
    if CURRENT.lock().unwrap().replace((id, child.clone())).is_some() {
        LIVE.store(false, Ordering::SeqCst);
    }
    std::thread::spawn(move || {
        let code = loop {
            match child.lock().unwrap().try_wait() {
                Ok(Some(status)) => break status.code(),
                Ok(None) => {}
                Err(_) => break None,
            }
            std::thread::sleep(EXIT_POLL);
        };
        let mut current = CURRENT.lock().unwrap();
        if current.as_ref().is_some_and(|(c, _)| *c == id) {
            *current = None;
            drop(current);
            LIVE.store(false, Ordering::SeqCst);
            emit(StreamEvent::Ended { code, started: started.load(Ordering::SeqCst) });
        }
    });
}

/// Kill the stream being watched, as when its launch is backed out of before
/// it showed. It ends quietly: the UI asked for it, so no `Ended` follows.
/// Nothing happens when there is no stream.
pub fn stop() {
    let Some((_, child)) = CURRENT.lock().unwrap().take() else {
        return;
    };
    LIVE.store(false, Ordering::SeqCst);
    let mut child = child.lock().unwrap();
    if let Err(e) = child.kill() {
        eprintln!("stream: kill: {e}");
    }
    // Reaped by the watcher's next look.
}

/// End the stream on screen, as "Home Player" in the in-game menu does. Unlike
/// `stop`, it ends the way any stream ends: the watcher sees the process go
/// and says `Ended`, so the homescreen and the backend do what they always do
/// then (the claim's grace countdown among it). Nothing happens when there is
/// no stream.
pub fn end() {
    let Some(child) = CURRENT.lock().unwrap().as_ref().map(|(_, child)| child.clone()) else {
        return;
    };
    let killed = child.lock().unwrap().kill();
    if let Err(e) = killed {
        eprintln!("stream: kill: {e}");
    }
}

/// Wait, at most `limit`, until no stream is watched: one ended has been
/// reaped and its `Ended` told. False if one is still there after it.
pub fn wait_gone(limit: Duration) -> bool {
    let until = std::time::Instant::now() + limit;
    loop {
        if CURRENT.lock().unwrap().is_none() {
            return true;
        }
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(EXIT_POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    /// The stream is global: one test at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    #[test]
    fn not_live_until_started() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let child = Command::new("sh")
            .args(["-c", r#"sleep 0.2; echo "Received first video packet"; sleep 0.2"#])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        watch(child);
        assert!(!is_live(), "a stream still connecting must leave the remote with the kiosk");
        std::thread::sleep(Duration::from_millis(300));
        assert!(is_live(), "the first video packet puts the stream on screen");
        std::thread::sleep(Duration::from_millis(400));
        assert!(!is_live(), "the process exiting ends the stream");
    }

    #[test]
    fn stop_kills_the_stream_and_is_harmless_twice() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let child = Command::new("sleep").arg("30").stdout(Stdio::piped()).spawn().unwrap();
        let pid = child.id();
        watch(child);
        stop();
        assert!(!is_live());
        std::thread::sleep(Duration::from_millis(300));
        // Gone: not even a zombie, as the watcher reaped it.
        assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists(), "the stream was not killed");
        stop();
        assert!(CURRENT.lock().unwrap().is_none());
    }

    #[test]
    fn waits_until_an_ended_stream_is_gone() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        assert!(wait_gone(Duration::from_millis(10)), "no stream is gone at once");
        let child = Command::new("sleep").arg("30").stdout(Stdio::piped()).spawn().unwrap();
        watch(child);
        assert!(!wait_gone(Duration::from_millis(150)), "a stream left running is not gone");
        end();
        assert!(wait_gone(Duration::from_secs(2)));
        // By then its end has been told, so what follows comes after it.
        assert!(CURRENT.lock().unwrap().is_none());
    }

    #[test]
    fn end_kills_the_stream_and_says_it_ended() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        static HEARD: Mutex<Vec<StreamEvent>> = Mutex::new(Vec::new());
        set_listener(|event| HEARD.lock().unwrap().push(event));
        HEARD.lock().unwrap().clear();
        let child = Command::new("sleep").arg("30").stdout(Stdio::piped()).spawn().unwrap();
        let pid = child.id();
        watch(child);
        end();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists(), "the stream was not killed");
        // Unlike `stop`, the way any other stream's end is told.
        assert_eq!(*HEARD.lock().unwrap(), vec![StreamEvent::Ended { code: None, started: false }]);
        assert!(CURRENT.lock().unwrap().is_none());
        end();
    }

    #[test]
    fn a_new_stream_over_a_live_one_starts_not_live() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut old = Command::new("sh")
            .args(["-c", r#"echo "Received first video packet"; sleep 30"#])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // Watched through a copy of its pipe, so the test keeps the handle to kill it.
        let pipe = old.stdout.take().unwrap();
        let watched = Command::new("cat").stdin(pipe).stdout(Stdio::piped()).spawn().unwrap();
        watch(watched);
        std::thread::sleep(Duration::from_millis(300));
        assert!(is_live(), "the first stream is up");

        let new = Command::new("sleep").arg("30").stdout(Stdio::piped()).spawn().unwrap();
        watch(new);
        assert!(!is_live(), "the new stream is still connecting: the remote is the kiosk's");

        stop();
        let _ = old.kill();
        let _ = old.wait();
    }
}
