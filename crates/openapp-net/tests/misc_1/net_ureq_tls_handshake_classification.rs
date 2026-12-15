//! p74h-06 — PIN the classification of a failed TLS handshake.
//!
//! Dialing `https://` at a cleartext peer makes rustls read non-TLS bytes and
//! abort the handshake. That failure surfaces as an `io::Error` of kind
//! `InvalidData`; `is_connect_kind` excludes `InvalidData`, so it classifies as
//! [`NetError::Io`] — NOT `Connect`, despite the intuition that a handshake is
//! part of connection establishment.
//!
//! This is a DECIDED contract, not a latent bug: phase-aware TLS
//! reclassification (surfacing a handshake/cert failure as `Connect`) is
//! deferred to the v0.2 security wave (see the `NetError::Connect` taxonomy
//! caveat). We pin EXACTLY ONE outcome (`Io`) — not "either is fine" — so the
//! classification cannot silently drift underneath us; the day v0.2 flips it to
//! `Connect`, this witness fails loudly and is updated deliberately.
//!
//! The loopback writes cleartext HTTP the INSTANT it accepts (without waiting to
//! read a request head — a TLS ClientHello has no `\r\n\r\n`, so a read-first
//! server would deadlock into a Timeout instead). rustls parses that cleartext
//! as a TLS record, fails, and the handshake aborts fast — well inside the
//! request deadline, which keeps this witness immune to a green-by-timeout.
use std::io::Write;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openapp_net::{fetch_blocking, NetError, Request};

/// A loopback that answers every connection with cleartext HTTP immediately —
/// rustls chokes on the non-TLS record and aborts the handshake.
struct CleartextTlsRejectServer {
    addr: SocketAddr,
    running: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl CleartextTlsRejectServer {
    fn spawn() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local_addr");
        let running = Arc::new(AtomicBool::new(true));
        let running_t = Arc::clone(&running);
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if !running_t.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { break };
                // Write cleartext at once — do NOT read the (binary) ClientHello
                // first, which would block waiting for an HTTP head that never
                // arrives. rustls reads this as a malformed TLS record.
                let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
                let _ = stream.flush();
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        });
        CleartextTlsRejectServer {
            addr,
            running,
            handle: Some(handle),
        }
    }

    fn https_url(&self) -> String {
        format!("https://{}", self.addr)
    }
}

impl Drop for CleartextTlsRejectServer {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr); // wake the blocked accept()
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn a_tls_handshake_failure_classifies_as_io_today() {
    let server = CleartextTlsRejectServer::spawn();
    let req = Request::get(server.https_url()).timeout(Duration::from_secs(5));

    let start = Instant::now();
    let err = fetch_blocking(&req).expect_err("a TLS handshake against a cleartext peer must fail");
    let elapsed = start.elapsed();

    // Immune to green-by-timeout: the handshake aborts fast, not at the deadline.
    assert!(
        elapsed < Duration::from_secs(3),
        "the handshake must abort promptly, not wait out the deadline; took {elapsed:?}"
    );
    // DECIDED contract: today a rustls handshake/cert failure is `Io`. If v0.2's
    // security wave reclassifies TLS-setup failures to `Connect`, update this
    // assertion deliberately — do not weaken it to accept both.
    assert!(
        matches!(err, NetError::Io { .. }),
        "a TLS handshake failure classifies as Io today (v0.2 revisits TLS taxonomy), got {err:?}"
    );
}
