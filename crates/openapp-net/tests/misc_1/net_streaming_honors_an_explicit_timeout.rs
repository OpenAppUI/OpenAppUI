//! An explicit `Request::timeout` bounds a STREAMED transfer too.
//!
//! The defect this pins: `fetch_streaming` silently ignored the whole-transfer
//! timeout a caller set, so `Request::post(..).timeout(180 s)` on a stream left
//! the body phase unbounded — a stalled peer parked the worker until it hung
//! up. A deadline the caller asked for applies on every path; only the 30 s
//! DEFAULT stays off the streaming path (a long stream must not be cut by a
//! deadline nobody asked for).
//!
//! Loopback: a full `200` head with a large `Content-Length`, a few body bytes,
//! then a 6 s stall. Band-aid-immune on two axes: the call returns well before
//! the stall ends (not green-by-hang), and it classifies as `Timeout` (not
//! green-by-any-error).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openapp_net::{fetch_streaming_blocking, NetError, Request};

struct StallMidBody {
    addr: SocketAddr,
    running: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl StallMidBody {
    fn spawn(hold: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local_addr");
        let running = Arc::new(AtomicBool::new(true));
        let alive = Arc::clone(&running);
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut chunk = [0u8; 512];
                let mut head = Vec::new();
                while let Ok(n) = stream.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    head.extend_from_slice(&chunk[..n]);
                    if head.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\nabcd",
                );
                let _ = stream.flush();
                let deadline = Instant::now() + hold;
                while Instant::now() < deadline && alive.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        });
        StallMidBody {
            addr,
            running,
            handle: Some(handle),
        }
    }
}

impl Drop for StallMidBody {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn an_explicit_timeout_aborts_a_stalled_stream() {
    let server = StallMidBody::spawn(Duration::from_secs(6));
    let req = Request::get(format!("http://{}", server.addr)).timeout(Duration::from_millis(300));

    let mut streamed = Vec::new();
    let start = Instant::now();
    let result = fetch_streaming_blocking(&req, |chunk| {
        streamed.extend_from_slice(chunk);
        ControlFlow::Continue(())
    });
    let elapsed = start.elapsed();

    assert!(
        elapsed < Duration::from_secs(3),
        "the caller's 300 ms deadline must end the stalled stream, not the 6 s hold; took {elapsed:?}"
    );
    assert!(
        matches!(result, Err(NetError::Timeout)),
        "an expired explicit deadline on a stream is a Timeout, got {result:?}"
    );
    assert_eq!(
        streamed, b"abcd",
        "the bytes before the stall still reached the sink"
    );
}
