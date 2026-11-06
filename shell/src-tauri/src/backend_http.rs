//! Fire-and-forget POSTs to the backend, for the work the shell does on its
//! own: the receiver's volume and the TV's power. Plain HTTP/1.1 over a socket,
//! as the backend sits on loopback and a client library would be the shell's
//! only use for one.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

pub const DEFAULT_BACKEND: &str = "http://127.0.0.1:9600";

/// `host:port` of an `http://` base URL; None for anything else.
pub fn authority(base: &str) -> Option<String> {
    let rest = base.strip_prefix("http://")?;
    let host = rest.split('/').next().filter(|h| !h.is_empty())?;
    Some(if host.contains(':') { host.to_string() } else { format!("{host}:80") })
}

/// The request bytes for a JSON POST.
pub fn request(authority: &str, path: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// POST `body` to `path` and return the status code.
pub fn post(base: &str, path: &str, body: &str) -> Result<u16, String> {
    // Home Assistant may be slow to answer; a volume step is not worth more.
    post_within(base, path, body, Duration::from_secs(8))
}

/// `post`, giving up on the answer after `wait`.
pub fn post_within(base: &str, path: &str, body: &str, wait: Duration) -> Result<u16, String> {
    let authority = authority(base).ok_or_else(|| format!("not an http:// backend: {base}"))?;
    let addr = authority
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or_else(|| format!("no address for {authority}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(wait));
    stream
        .write_all(request(&authority, path, body).as_bytes())
        .map_err(|e| e.to_string())?;
    let mut head = [0u8; 16];
    let n = stream.read(&mut head).map_err(|e| e.to_string())?;
    std::str::from_utf8(&head[..n])
        .ok()
        .and_then(|s| s.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| "unreadable response".to_string())
}

/// `post`, off the calling thread, logging what fails.
pub fn post_in_background(base: String, path: &'static str, body: String) {
    std::thread::spawn(move || match post(&base, path, &body) {
        Ok(code) if (200..300).contains(&code) => {}
        Ok(code) => eprintln!("POST {path}: backend answered {code}"),
        Err(e) => eprintln!("POST {path}: {e}"),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authority_of_http_urls() {
        assert_eq!(authority("http://127.0.0.1:9600").as_deref(), Some("127.0.0.1:9600"));
        assert_eq!(authority("http://box.lan:9600/").as_deref(), Some("box.lan:9600"));
        assert_eq!(authority("http://box.lan").as_deref(), Some("box.lan:80"));
    }

    #[test]
    fn https_and_junk_are_refused() {
        assert_eq!(authority("https://box.lan:9600"), None);
        assert_eq!(authority("http://"), None);
        assert_eq!(authority("box.lan"), None);
    }

    #[test]
    fn request_is_a_complete_json_post() {
        let r = request("127.0.0.1:9600", "/home-assistant/tv/on", "{}");
        assert!(r.starts_with("POST /home-assistant/tv/on HTTP/1.1\r\n"));
        assert!(r.contains("Host: 127.0.0.1:9600\r\n"));
        assert!(r.contains("Content-Length: 2\r\n"));
        assert!(r.ends_with("\r\n\r\n{}"));
    }

    #[test]
    fn post_reads_the_status() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 512];
            let _ = s.read(&mut buf);
            s.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
        });
        assert_eq!(post(&format!("http://127.0.0.1:{port}"), "/x", "{}"), Ok(204));
    }
}
