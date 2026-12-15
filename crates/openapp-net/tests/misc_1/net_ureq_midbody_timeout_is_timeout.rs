//! p74h-01 — a whole-transfer deadline that fires DURING the body read maps to
//! [`NetError::Timeout`], not [`NetError::Io`].
//!
//! `ureq` returns `Ok(Response)` the instant the response HEADERS parse — the
//! body is a lazy reader. So a `timeout_global` that expires while OUR chunked
//! read loop is draining the body surfaces at `reader.read()` as an
//! `io::Error` that WRAPS `ureq::Error::Timeout`. The header-path error map is
//! never consulted for that read, so the loop must itself recover the wrapped
//! timeout.
//!
//! The loopback writes a full 200 head with a huge `Content-Length`, flushes a
//! few body bytes, then holds far past the deadline. The client reads the
//! prefix, blocks for more, and the 300 ms global deadline aborts the read
//! mid-body.
//!
//! Band-aid-immune on TWO axes:
//!   * `elapsed < 3 s` — the deadline MUST fire (a green-by-hang, where the
//!     read blocks for the full server hold, fails this).
//!   * `matches!(.., NetError::Timeout)` — a green-by-any-error (the pre-fix
//!     `NetError::Io`) fails this. The pair pins the exact classification.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openapp_net::{fetch_blocking, NetError, Request};

/// A one-shot loopback that sends headers + a partial body, then stalls so the
/// client's read blocks until its own deadline fires.
struct MidBodyStallServer {
    addr: SocketAddr,
    running: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MidBodyStallServer {
    fn spawn(hold: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local_addr");
        let running = Arc::new(AtomicBool::new(true));
        let running_thread = Arc::clone(&running);
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                // Drain the request head so the server is a well-behaved peer.
                let mut chunk = [0u8; 512];
                let mut buf = Vec::new();
                while let Ok(n) = stream.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                // Advertise a body far larger than what we send, then stall:
                // the client reads "abcd" and then blocks awaiting the rest.
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\nabcd",
                );
                let _ = stream.flush();
                // Hold well past the client's deadline, polling `running` so
                // drop tears the thread down promptly.
                let deadline = Instant::now() + hold;
                while Instant::now() < deadline && running_thread.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        });
        MidBodyStallServer {
            addr,
            running,
            handle: Some(handle),
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

impl Drop for MidBodyStallServer {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        // Wake a still-blocked accept() so the thread can observe `running`.
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn a_midbody_global_timeout_maps_to_timeout_not_io() {
    let server = MidBodyStallServer::spawn(Duration::from_secs(6));
    let req = Request::get(server.base_url()).timeout(Duration::from_millis(300));

    let start = Instant::now();
    let err = fetch_blocking(&req).expect_err("a stalled mid-body read cannot complete");
    let elapsed = start.elapsed();

    // The deadline MUST have fired — not the full 6 s server hold. Immune to a
    // green-by-hang (a read that blocks for the whole body would blow past 3 s).
    assert!(
        elapsed < Duration::from_secs(3),
        "the 300 ms deadline must abort the mid-body read, not wait out the 6 s hold; took {elapsed:?}"
    );
    // And the classification is Timeout, not the pre-fix Io. Immune to a
    // green-by-any-error: only the production symbol's Timeout variant passes.
    assert!(
        matches!(err, NetError::Timeout),
        "a mid-body deadline must classify as Timeout, got {err:?}"
    );
}
