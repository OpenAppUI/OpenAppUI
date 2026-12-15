//! covB — the bundled `ureq` transport transmits the request VERB and the
//! request HEADERS onto the wire.
//!
//! Two seams the existing loopback suite (GET-only) never exercises:
//!   * `http_method` — each `Method` must map to its HTTP verb token. A wrong
//!     arm (e.g. `Patch => GET`) would put the wrong verb on the wire.
//!   * the request-header loop in `UreqClient::execute` — every `(name, value)`
//!     the caller appended with `Request::header` must reach the wire.
//!
//! Band-aid-immune + hermetic: a `127.0.0.1` loopback (R4 — never the real
//! internet) READS the request line + headers off the socket and records what it
//! actually received. The assertions read that server-side wire record, not a
//! client-side proxy or a source string — if the mapping/loop regressed, the
//! bytes the server saw would differ and the test fails.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use openapp_net::{fetch_blocking, Method, Request};

/// What the server parsed off one accepted connection's request head.
#[derive(Clone, Debug, Default)]
struct WireRequest {
    /// The verb token from the request line (`"POST"`, `"HEAD"`, …).
    method: String,
    /// Every header line, in the order received (name trimmed, value trimmed).
    headers: Vec<(String, String)>,
}

/// A loopback that records the request line + headers of each connection, then
/// replies with a minimal complete `200`. `Connection: close` ⇒ one request per
/// connection, so sequential `fetch_blocking` calls are cleanly separated.
struct RecordingServer {
    addr: SocketAddr,
    running: Arc<AtomicBool>,
    seen: Arc<Mutex<Vec<WireRequest>>>,
    handle: Option<JoinHandle<()>>,
}

impl RecordingServer {
    fn spawn() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local_addr");
        let running = Arc::new(AtomicBool::new(true));
        let seen = Arc::new(Mutex::new(Vec::<WireRequest>::new()));

        let running_t = Arc::clone(&running);
        let seen_t = Arc::clone(&seen);
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if !running_t.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { break };
                // Record BEFORE replying: the record thus happens-before the
                // response write, which happens-before the client's read that
                // completes `fetch_blocking` — so the record is guaranteed
                // visible once the fetch returns.
                if let Some(req) = read_request_head(&mut stream) {
                    seen_t.lock().unwrap().push(req);
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                );
                let _ = stream.flush();
            }
        });

        RecordingServer {
            addr,
            running,
            seen,
            handle: Some(handle),
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn recorded(&self) -> Vec<WireRequest> {
        self.seen.lock().unwrap().clone()
    }
}

impl Drop for RecordingServer {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr); // wake the blocked accept()
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Read a request head (up to the blank line `\r\n\r\n`) and parse the verb +
/// header lines out of it. Returns `None` if the peer sent nothing.
fn read_request_head(stream: &mut TcpStream) -> Option<WireRequest> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 16 * 1024 {
            break; // defensive: never buffer an unbounded head
        }
    }
    if buf.is_empty() {
        return None;
    }
    let head = String::from_utf8_lossy(&buf);
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?;
    // "POST /path HTTP/1.1" → "POST"
    let method = request_line.split_whitespace().next()?.to_string();
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            break; // the blank line — end of the head
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    Some(WireRequest { method, headers })
}

#[test]
fn each_method_reaches_the_wire_as_its_http_verb() {
    // GET is included as a control (it proves the harness reports the ACTUAL
    // verb rather than a constant); POST/PUT/DELETE/HEAD/PATCH are the new
    // coverage the GET-only loopback suite never had.
    let cases = [
        (Method::Get, "GET"),
        (Method::Post, "POST"),
        (Method::Put, "PUT"),
        (Method::Delete, "DELETE"),
        (Method::Head, "HEAD"),
        (Method::Patch, "PATCH"),
    ];

    for (method, expected_token) in cases {
        // A fresh server per case ⇒ exactly one recorded request, no ordering
        // assumptions across connections.
        let server = RecordingServer::spawn();
        let req = Request::new(method, server.base_url());

        let resp = fetch_blocking(&req)
            .unwrap_or_else(|e| panic!("{expected_token} exchange must complete Ok, got {e:?}"));
        assert_eq!(
            resp.status(),
            200,
            "the loopback replies 200 for every verb"
        );

        let recorded = server.recorded();
        assert_eq!(
            recorded.len(),
            1,
            "exactly one request must reach the wire for {expected_token}"
        );
        assert_eq!(
            recorded[0].method, expected_token,
            "Method::{method:?} must be transmitted on the wire as {expected_token:?}"
        );
    }
}

#[test]
fn request_headers_are_transmitted_to_the_wire() {
    let server = RecordingServer::spawn();
    // Two distinct caller-appended headers. The header loop in `execute` must
    // put BOTH on the wire (order-independent) with their exact values.
    let req = Request::get(server.base_url())
        .header("X-A", "1")
        .header("X-B", "2");

    let resp = fetch_blocking(&req).expect("a completed exchange resolves Ok");
    assert_eq!(resp.status(), 200);

    let recorded = server.recorded();
    assert_eq!(recorded.len(), 1, "exactly one request must reach the wire");
    let got = &recorded[0].headers;

    // Case-insensitive name match (an HTTP stack may canonicalize header-name
    // case on the wire); the VALUE must be exact. Both must be present — the
    // proof the loop iterated every appended header, not just the first.
    let find = |name: &str| -> Option<&str> {
        got.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(
        find("X-A"),
        Some("1"),
        "the first appended request header must reach the wire; saw {got:?}"
    );
    assert_eq!(
        find("X-B"),
        Some("2"),
        "the second appended request header must reach the wire; saw {got:?}"
    );
}
