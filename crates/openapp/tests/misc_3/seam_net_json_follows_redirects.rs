//! `.json(..)` keeps a request's redirect behaviour; a credential still stops it.
//!
//! The defect this pins: the transport treats ANY caller header as a possible
//! credential and stops following redirects, and `RequestJsonExt::json` adds a
//! `content-type` header — so every JSON request silently stopped following
//! redirects. `content-type` describes the body; it is not a credential.
//!
//! Loopback (one thread, two connections): `/source` answers `303 See Other`
//! to `/sink`, `/sink` answers `200 reached-sink`. Observable: the status and
//! body the app gets back, and whether the sink was dialed at all.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use openapp::net::{fetch_blocking, Request, RequestJsonExt};

struct RedirectToSink {
    base: String,
    sink_hits: Arc<AtomicUsize>,
}

fn spawn_redirect_to_sink() -> RedirectToSink {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let sink_hits = Arc::new(AtomicUsize::new(0));
    let hits = Arc::clone(&sink_hits);
    std::thread::spawn(move || {
        for stream in listener.incoming().take(2) {
            let Ok(mut stream) = stream else { return };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut head = Vec::new();
            let mut chunk = [0u8; 1024];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => head.extend_from_slice(&chunk[..n]),
                }
            }
            let Some(end) = head.windows(4).position(|w| w == b"\r\n\r\n") else {
                return;
            };
            let headers = String::from_utf8_lossy(&head[..end]);
            let content_length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if name.eq_ignore_ascii_case("content-length") {
                        value.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            // Closing a socket with unread POST bytes can reset the connection
            // on Windows before the client receives the redirect.
            let buffered_body = head.len() - end - 4;
            let remaining = content_length.saturating_sub(buffered_body);
            if std::io::copy(
                &mut (&mut stream).take(remaining as u64),
                &mut std::io::sink(),
            )
            .ok()
                != Some(remaining as u64)
            {
                return;
            }
            let line = headers.lines().next().unwrap_or_default().to_string();
            let reply: &[u8] = if line.contains(" /sink ") {
                hits.fetch_add(1, Ordering::SeqCst);
                b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\nreached-sink"
            } else {
                b"HTTP/1.1 303 See Other\r\nLocation: /sink\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            };
            let _ = stream.write_all(reply);
            let _ = stream.flush();
        }
    });
    RedirectToSink { base, sink_hits }
}

#[test]
fn a_json_request_follows_the_redirect() {
    let server = spawn_redirect_to_sink();
    let req = Request::post(format!("{}/source", server.base))
        .json(&vec![1_u32, 2, 3])
        .expect("serialize");
    let resp = fetch_blocking(&req).expect("the exchange completes");
    assert_eq!(
        resp.status(),
        200,
        "a JSON request must follow the 303 to the sink"
    );
    assert_eq!(resp.body(), b"reached-sink");
    assert_eq!(server.sink_hits.load(Ordering::SeqCst), 1);
}

#[test]
fn a_json_request_with_a_credential_still_does_not_follow() {
    let server = spawn_redirect_to_sink();
    let req = Request::post(format!("{}/source", server.base))
        .header("x-api-key", "sk-test-not-a-secret")
        .json(&vec![1_u32])
        .expect("serialize");
    let resp = fetch_blocking(&req).expect("a capped redirect is a completed exchange");
    assert_eq!(
        resp.status(),
        303,
        "a credential-bearing request returns the redirect itself"
    );
    assert_eq!(
        server.sink_hits.load(Ordering::SeqCst),
        0,
        "the credential never reaches the sink"
    );
}
