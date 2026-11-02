//! Watch a Moonlight process for the life of its stream.

use std::io::{BufRead, BufReader, Read};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use home_player_shell_core::bridge::stream::{line_means_started, StreamEvent};

static LIVE: AtomicBool = AtomicBool::new(false);
static LISTENER: OnceLock<Box<dyn Fn(StreamEvent) + Send + Sync>> = OnceLock::new();

/// Whether a stream is on screen. Input must not reach the hidden UI meanwhile:
/// a press meant for the game could launch something behind it.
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

fn scan_output(pipe: impl Read + Send + 'static, started: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            if line_means_started(&line) && !started.swap(true, Ordering::SeqCst) {
                emit(StreamEvent::Started);
            }
        }
    });
}

pub fn watch(mut child: Child) {
    LIVE.store(true, Ordering::SeqCst);
    let started = Arc::new(AtomicBool::new(false));
    if let Some(out) = child.stdout.take() {
        scan_output(out, started.clone());
    }
    if let Some(err) = child.stderr.take() {
        scan_output(err, started.clone());
    }
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|status| status.code());
        LIVE.store(false, Ordering::SeqCst);
        emit(StreamEvent::Ended { code, started: started.load(Ordering::SeqCst) });
    });
}
