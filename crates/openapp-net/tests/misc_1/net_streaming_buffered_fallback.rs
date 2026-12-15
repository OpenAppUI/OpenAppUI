//! The `HttpClient::execute_streaming` DEFAULT — a client that implements only
//! the buffered `execute` still works through the streaming API: it buffers the
//! whole body, then replays it through the sink in ONE call (an empty body makes
//! NO call). This is the additive, defaulted capability-method contract (§13.5
//! decision 3): an existing `impl HttpClient` inherits streaming unchanged.
//!
//! Its own test binary → a fresh process-global client `OnceLock`
//! (first-install-wins), so the installed fake cannot leak into the real-ureq
//! streaming tests in `net_streaming.rs`.

use std::ops::ControlFlow;
use std::sync::Arc;

use openapp_net::{fetch_streaming_blocking, HttpClient, NetError, Request, Response};

/// A buffered-only client: it defines `execute` and deliberately does NOT
/// override `execute_streaming`, so the default buffered-replay path is
/// exercised. Keyed on the URL so one installed instance serves both cases (the
/// process-global slot is first-install-wins, so a single binary installs once).
struct BufferedOnlyClient;

impl HttpClient for BufferedOnlyClient {
    fn execute(&self, request: &Request) -> Result<Response, NetError> {
        if request.url().contains("empty") {
            Ok(Response::new(204, Vec::new(), Vec::new()))
        } else {
            Ok(Response::new(
                200,
                vec![("content-type".to_string(), "text/plain".to_string())],
                b"the whole body at once".to_vec(),
            ))
        }
    }
}

#[test]
fn execute_only_client_streams_via_buffered_fallback() {
    let _ = openapp_net::install_http_client(Arc::new(BufferedOnlyClient));

    // Non-empty body: the fallback replays it through the sink in EXACTLY one
    // call, and the outcome carries the buffered status/headers/length.
    let mut calls: Vec<Vec<u8>> = Vec::new();
    let outcome = fetch_streaming_blocking(&Request::get("http://api.invalid/thing"), |chunk| {
        calls.push(chunk.to_vec());
        ControlFlow::Continue(())
    })
    .expect("the buffered fallback returns Ok");

    assert_eq!(outcome.status(), 200);
    assert_eq!(outcome.header("content-type"), Some("text/plain"));
    assert_eq!(
        calls.len(),
        1,
        "the fallback replays the body in ONE sink call"
    );
    assert_eq!(calls[0], b"the whole body at once");
    assert_eq!(outcome.bytes_streamed(), calls[0].len() as u64);

    // Empty body: zero sink calls, and the outcome still reports the status.
    let mut empty_calls = 0usize;
    let outcome = fetch_streaming_blocking(&Request::get("http://api.invalid/empty"), |_chunk| {
        empty_calls += 1;
        ControlFlow::Continue(())
    })
    .expect("the buffered fallback returns Ok for an empty body");

    assert_eq!(outcome.status(), 204);
    assert_eq!(outcome.bytes_streamed(), 0);
    assert_eq!(empty_calls, 0, "an empty buffered body makes NO sink call");
}
