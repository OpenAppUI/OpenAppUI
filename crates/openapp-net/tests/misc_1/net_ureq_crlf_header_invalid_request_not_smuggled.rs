//! p74h-04 — a CRLF-injected (or empty-name) header is rejected as
//! [`NetError::InvalidRequest`], and NOTHING reaches the wire.
//!
//! `Request::header` stores name/value verbatim; the `http` builder defers its
//! validation to `.body()`, which the transport `?`-returns BEFORE `agent.run()`
//! ever dials. So injection is structurally impossible — no request is
//! transmitted. The pre-fix defect was only the VARIANT: that build failure was
//! mislabelled `InvalidUrl` ("the URL did not parse"), misdirecting debugging.
//!
//! The two invariants are pinned TOGETHER so a bare variant rename cannot green
//! the test:
//!   * `matches!(err, NetError::InvalidRequest { .. })` — the corrected class.
//!   * the loopback accepted ZERO connections and captured ZERO bytes (and in
//!     particular never saw `Injected`) — the no-smuggling guarantee. If a
//!     future edit renamed the variant but moved the `?` past `agent.run()`,
//!     the injected header WOULD hit the wire and this half fails.
use std::io::Read;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use openapp_net::{fetch_blocking, NetError, Request};

/// A loopback that records how many connections it accepted and every byte it
/// received — the band-aid-immune proof that no request was transmitted.
struct CapturingServer {
    addr: SocketAddr,
    running: Arc<AtomicBool>,
    accepted: Arc<AtomicU32>,
    received: Arc<Mutex<Vec<u8>>>,
    handle: Option<JoinHandle<()>>,
}

impl CapturingServer {
    fn spawn() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        listener.set_nonblocking(false).ok();
        let addr = listener.local_addr().expect("local_addr");
        let running = Arc::new(AtomicBool::new(true));
        let accepted = Arc::new(AtomicU32::new(0));
        let received = Arc::new(Mutex::new(Vec::<u8>::new()));

        let running_t = Arc::clone(&running);
        let accepted_t = Arc::clone(&accepted);
        let received_t = Arc::clone(&received);
        let handle = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if !running_t.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { break };
                // A real connection arrived — count it and slurp what it sends.
                accepted_t.fetch_add(1, Ordering::SeqCst);
                let mut chunk = [0u8; 512];
                if let Ok(n) = stream.read(&mut chunk) {
                    received_t.lock().unwrap().extend_from_slice(&chunk[..n]);
                }
            }
        });

        CapturingServer {
            addr,
            running,
            accepted,
            received,
            handle: Some(handle),
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn accepted_count(&self) -> u32 {
        self.accepted.load(Ordering::SeqCst)
    }

    fn received_bytes(&self) -> Vec<u8> {
        self.received.lock().unwrap().clone()
    }
}

impl Drop for CapturingServer {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr); // wake the blocked accept()
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn a_crlf_injected_header_is_invalid_request_and_never_transmitted() {
    let server = CapturingServer::spawn();
    // A value carrying CRLF + a smuggled header line. `http`'s HeaderValue
    // rejects `\r`/`\n`, so assembly fails before any dial.
    let req = Request::get(server.base_url()).header("X-Probe", "a\r\nInjected: 1");

    let err = fetch_blocking(&req).expect_err("a CRLF-bearing header cannot be assembled");

    assert!(
        matches!(err, NetError::InvalidRequest { .. }),
        "a rejected header must classify as InvalidRequest, got {err:?}"
    );

    // Give any (erroneously) dialed connection a beat to land, then prove the
    // wire stayed silent: no accept, no bytes, and specifically no `Injected`.
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(
        server.accepted_count(),
        0,
        "no connection may be made when the request is unassemblable"
    );
    let received = server.received_bytes();
    assert!(
        received.is_empty(),
        "the server must receive zero bytes; got {received:?}"
    );
    assert!(
        !received
            .windows(b"Injected".len())
            .any(|w| w == b"Injected"),
        "the injected header line must never reach the wire"
    );
}

#[test]
fn an_empty_header_name_is_invalid_request_and_never_transmitted() {
    let server = CapturingServer::spawn();
    // An empty header name is likewise rejected by the `http` builder.
    let req = Request::get(server.base_url()).header("", "value");

    let err = fetch_blocking(&req).expect_err("an empty header name cannot be assembled");

    assert!(
        matches!(err, NetError::InvalidRequest { .. }),
        "an empty header name must classify as InvalidRequest, got {err:?}"
    );

    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(
        server.accepted_count(),
        0,
        "no connection may be made when the request is unassemblable"
    );
    assert!(
        server.received_bytes().is_empty(),
        "the server must receive zero bytes for an unassemblable request"
    );
}

/// The dedicated builder must reject the same bytes as an ordinary header,
/// rather than letting ureq's configuration path panic before connecting.
#[test]
fn crlf_user_agent_returns_invalid_request_in_buffered_transport() {
    let client = openapp_net::ureq_client();
    let request = Request::get("http://127.0.0.1:1").timeout(Duration::from_millis(100));
    let invalid = "app\r\nInjected: value";
    assert!(matches!(
        client.execute(&request.clone().header("User-Agent", invalid)),
        Err(NetError::InvalidRequest { .. })
    ));

    let result = client.execute(&request.user_agent(invalid));
    assert!(
        matches!(result, Err(NetError::InvalidRequest { .. })),
        "the User-Agent builder must reject invalid bytes without panicking: {result:?}"
    );
}

#[test]
fn crlf_user_agent_returns_invalid_request_in_streaming_transport() {
    let client = openapp_net::ureq_client();
    let request = Request::get("http://127.0.0.1:1")
        .timeout_connect(Duration::from_millis(100))
        .timeout_recv_response(Duration::from_millis(100))
        .timeout_recv_body(Duration::from_millis(100))
        .user_agent("app\r\nInjected: value");
    let result = client.execute_streaming(&request, None, &mut |_| {
        panic!("an invalid User-Agent must never deliver response bytes")
    });
    assert!(
        matches!(result, Err(NetError::InvalidRequest { .. })),
        "streaming must reject invalid User-Agent bytes without panicking: {result:?}"
    );
}
