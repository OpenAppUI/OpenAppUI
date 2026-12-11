//! Hermetic loopback HTTP/1.1 harness for the `ureq` transport witnesses.
//!
//! A `LoopbackServer` binds a `127.0.0.1` `TcpListener` on an ephemeral port and
//! serves ONE canned behaviour on a background thread — enough to falsify the
//! transport error taxonomy without ever touching an external host (R4). Four
//! modes cover the witness surface:
//!
//! - [`LoopbackServer::canned`] — a fixed status + headers + body.
//! - [`LoopbackServer::stall`] — accept, read the request, then hold before any
//!   write (drives `Timeout`).
//! - [`LoopbackServer::oversend`] — advertise a huge `Content-Length` and stream
//!   filler, recording how much actually crossed the wire and whether the peer
//!   dropped the connection (drives the band-aid-immune `TooLarge` witness).
//! - [`LoopbackServer::redirect_chain`] — N `302` hops then a `200` sentinel.
//!
//! Every response carries `Connection: close`, so each hop / request is a fresh
//! accepted connection — the single accept loop handles redirects without
//! keep-alive bookkeeping. The server tears down promptly on drop: the accept
//! loop and every long hold poll a shared `running` flag, and drop wakes a

//! blocked `accept()` with a throwaway self-connect.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// What the server writes back per accepted connection.
#[derive(Clone)]
enum Mode {
    /// Fixed status + headers + body.
    Canned {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
    /// Read the request, then hold (polling `running`) before writing anything.
    Stall { hold: Duration },
    /// Advertise `total` bytes, then stream filler until done or the peer drops.
    OverSend { total: u64 },
    /// `n` redirect hops (`/` → `/hop1` → … → `/hop{n}`), then a `200` sentinel.
    RedirectChain { hops: u32 },
    /// A SEC-8 credential-leak probe. Any dialed path other than `/sink` returns
    /// a `307` to `/sink` on this server's own authority; `/sink` RECORDS the
    /// request headers it received (into [`LoopbackServer::sink`]) and returns a
    /// `200`. A GET is followed on a `307` (no body to replay) and every custom
    /// header is replayed verbatim, so pre-SEC-8 the credential lands at `/sink`;
    /// with the guard the `307` is returned unfollowed and `/sink` is never
    /// dialed. Host-agnostic: the guard suppresses following any redirect (not
    /// only a cross-host one) when a header is present, so a same-authority hop is
    /// a hermetic, reliable witness of it — the real-world cross-origin leak is a
    /// strict subset the same guard also blocks.
    CrossHostRedirectToSink,
}

/// Cross-thread record of what the [`Mode::OverSend`] responder actually did.
///
/// Read by the `TooLarge` witness AFTER `fetch_blocking` returns to prove the
/// connection was torn down mid-stream (band-aid-immune): a real byte counter,
/// not a client-side return-value proxy.
#[derive(Default, Debug, Clone)]
pub struct OverSendState {
    /// Total bytes the server pushed onto the socket before it stopped.
    pub bytes_written: u64,
    /// The server saw the peer drop the connection (a write error).
    pub broken_pipe_observed: bool,
    /// The server wrote all `total` bytes with a clean EOF (peer read it all).
    pub finished: bool,
}

/// Shared record of the headers observed at the SEC-8 redirect `/sink` target —
/// `None` until (and unless) a request is followed there.
type SinkRecord = Arc<Mutex<Option<Vec<(String, String)>>>>;

/// A single-behaviour `127.0.0.1` HTTP/1.1 server on a background thread.
pub struct LoopbackServer {
    addr: SocketAddr,
    running: Arc<AtomicBool>,
    over_send: Arc<Mutex<OverSendState>>,
    /// The headers observed at the [`Mode::CrossHostRedirectToSink`] `/sink`
    /// target. The SEC-8 witness reads this AFTER `fetch_blocking` returns to
    /// prove the redirect target was never dialed while a caller header was
    /// present.
    sink: SinkRecord,
    handle: Option<JoinHandle<()>>,
}

impl LoopbackServer {
    /// Serve a fixed `status` + `headers` + `body` on every connection.
    pub fn canned(status: u16, headers: &[(&str, &str)], body: &[u8]) -> Self {
        let headers = headers
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        Self::spawn(Mode::Canned {
            status,
            headers,
            body: body.to_vec(),
        })
    }

    /// Accept + read the request, then hold `hold` before writing anything.
    pub fn stall(hold: Duration) -> Self {
        Self::spawn(Mode::Stall { hold })
    }

    /// Advertise `total` bytes and stream filler until done or the peer drops.
    pub fn oversend(total: u64) -> Self {
        Self::spawn(Mode::OverSend { total })
    }

    /// `hops` `302` redirects (`/` → `/hop1` → …), then a `200` sentinel body.
    pub fn redirect_chain(hops: u32) -> Self {
        Self::spawn(Mode::RedirectChain { hops })
    }

    /// A SEC-8 credential-leak probe: any path but `/sink` `307`-redirects to a
    /// `/sink` that records the headers it receives (see [`sink_headers`]).
    ///
    /// [`sink_headers`]: LoopbackServer::sink_headers
    pub fn cross_host_redirect_to_sink() -> Self {
        Self::spawn(Mode::CrossHostRedirectToSink)
    }

    /// The base URL clients dial: `http://127.0.0.1:{port}`.
    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// The headers the [`Mode::CrossHostRedirectToSink`] `/sink` target observed,
    /// or `None` if it was never reached (the redirect was not followed). Header
    /// names are lower-cased. Read AFTER `fetch_blocking` returns.
    pub fn sink_headers(&self) -> Option<Vec<(String, String)>> {
        self.sink.lock().unwrap().clone()
    }

    /// A handle to the [`OverSendState`] the [`Mode::OverSend`] responder fills.
    pub fn over_send_state(&self) -> Arc<Mutex<OverSendState>> {
        Arc::clone(&self.over_send)
    }

    /// Poll the over-send record until the connection settles (peer dropped or a
    /// clean finish) or `timeout` elapses. Bounded poll on a real condition —
    /// not a fixed sleep hoping for a race to resolve.
    pub fn wait_over_send_settled(&self, timeout: Duration) -> OverSendState {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let state = self.over_send.lock().unwrap();
                if state.broken_pipe_observed || state.finished {
                    return state.clone();
                }
            }
            if Instant::now() >= deadline {
                return self.over_send.lock().unwrap().clone();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn spawn(mode: Mode) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local_addr");
        let running = Arc::new(AtomicBool::new(true));
        let over_send = Arc::new(Mutex::new(OverSendState::default()));
        let sink = Arc::new(Mutex::new(None));
        let base = format!("http://{addr}");

        let running_thread = Arc::clone(&running);
        let over_send_thread = Arc::clone(&over_send);
        let sink_thread = Arc::clone(&sink);
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if !running_thread.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { break };
                handle_conn(
                    stream,
                    &mode,
                    &base,
                    &running_thread,
                    &over_send_thread,
                    &sink_thread,
                );
            }
        });

        LoopbackServer {
            addr,
            running,
            over_send,
            sink,
            handle: Some(handle),
        }
    }
}

impl Drop for LoopbackServer {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        // Wake a blocked `accept()` so the loop re-checks `running` and exits.
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Read the request head (up to `\r\n\r\n`) and return the request-target path
/// plus the parsed request headers (name lower-cased, value trimmed). A missing
/// or malformed request-line path degrades to `/`.
fn read_request_head(stream: &mut TcpStream) -> (String, Vec<(String, String)>) {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    while let Ok(n) = stream.read(&mut chunk) {
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 16 * 1024 {
            break; // defensive: never buffer an unbounded request head
        }
    }
    let head = String::from_utf8_lossy(&buf);
    // `str::lines` splits on `\n` and strips the trailing `\r`.
    let mut lines = head.lines();
    // Request line: "GET /path HTTP/1.1" → "/path".
    let path = lines
        .next()
        .and_then(|first| first.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();
    // Header lines run until the blank line that separates head from body.
    let headers = lines
        .take_while(|l| !l.is_empty())
        .filter_map(|l| {
            l.split_once(':')
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        })
        .collect();
    (path, headers)
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        400 => "Bad Request",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Status",
    }
}

fn handle_conn(
    mut stream: TcpStream,
    mode: &Mode,
    base: &str,
    running: &Arc<AtomicBool>,
    over_send: &Arc<Mutex<OverSendState>>,
    sink: &SinkRecord,
) {
    let (path, req_headers) = read_request_head(&mut stream);

    match mode {
        Mode::Canned {
            status,
            headers,
            body,
        } => {
            let mut head = format!(
                "HTTP/1.1 {status} {}\r\nConnection: close\r\nContent-Length: {}\r\n",
                reason_phrase(*status),
                body.len()
            );
            for (k, v) in headers {
                head.push_str(&format!("{k}: {v}\r\n"));
            }
            head.push_str("\r\n");
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
            let _ = stream.flush();
        }
        Mode::Stall { hold } => {
            // Hold without writing, polling `running` so drop tears down fast.
            let deadline = Instant::now() + *hold;
            while Instant::now() < deadline && running.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(25));
            }
            // A late token write may hit a peer that already timed out — ignore.
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        }
        Mode::OverSend { total } => {
            let head =
                format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {total}\r\n\r\n");
            if stream.write_all(head.as_bytes()).is_err() {
                let mut s = over_send.lock().unwrap();
                s.broken_pipe_observed = true;
                return;
            }
            let chunk = [0u8; 64 * 1024];
            let mut sent: u64 = 0;
            while sent < *total && running.load(Ordering::SeqCst) {
                let remaining = (*total - sent).min(chunk.len() as u64) as usize;
                match stream.write(&chunk[..remaining]) {
                    Ok(0) => {
                        let mut s = over_send.lock().unwrap();
                        s.broken_pipe_observed = true;
                        break;
                    }
                    Ok(n) => {
                        sent += n as u64;
                        over_send.lock().unwrap().bytes_written = sent;
                    }
                    Err(_) => {
                        // Peer dropped the connection mid-stream (EPIPE / ECONNRESET).
                        let mut s = over_send.lock().unwrap();
                        s.broken_pipe_observed = true;
                        break;
                    }
                }
            }
            if sent >= *total {
                let mut s = over_send.lock().unwrap();
                s.bytes_written = sent;
                s.finished = true;
            }
            let _ = stream.flush();
        }
        Mode::RedirectChain { hops } => {
            // Which hop is this? "/" is hop 0, "/hop{k}" is hop k.
            let current: u32 = if path == "/" {
                0
            } else {
                path.trim_start_matches("/hop").parse().unwrap_or(0)
            };
            let response = if current < *hops {
                let next = current + 1;
                format!(
                    "HTTP/1.1 302 Found\r\nConnection: close\r\nLocation: {base}/hop{next}\r\nContent-Length: 0\r\n\r\n"
                )
            } else {
                let body = b"final";
                format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                ) + &String::from_utf8_lossy(body)
            };
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
        Mode::CrossHostRedirectToSink => {
            if path.starts_with("/sink") {
                // The redirect TARGET: record the headers that arrived, 200 back.
                // Reaching here at all means the redirect WAS followed with the
                // caller's headers intact — the pre-SEC-8 leak.
                *sink.lock().unwrap() = Some(req_headers);
                let body = b"reached-sink";
                let response = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                ) + &String::from_utf8_lossy(body);
                let _ = stream.write_all(response.as_bytes());
            } else {
                // The dialed source: a 307 to `/sink` on this same authority. A
                // GET is followed on a 307 (no body to replay) and forwards every
                // custom header, so absent the guard the credential lands at the
                // sink above.
                let response = format!(
                    "HTTP/1.1 307 Temporary Redirect\r\nConnection: close\r\nLocation: {base}/sink\r\nContent-Length: 0\r\n\r\n"
                );
                let _ = stream.write_all(response.as_bytes());
            }
            let _ = stream.flush();
        }
    }
}
