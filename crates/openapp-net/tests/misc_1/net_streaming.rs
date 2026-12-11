//! Streaming transfers (`fetch_streaming_blocking`) over the bundled `ureq`
//! client and the native `file://` reader — §13.5 v0.2 streaming surface.
//!
//! Band-aid-immune where it counts: the cap test proves the connection is torn
//! down mid-stream (a real cross-thread byte counter, not a return-value proxy),
//! and the incremental test proves a >64 KiB body reaches the sink in more than
//! one call rather than being buffered whole and replayed once.
//!
//! `fetch_streaming_blocking` runs synchronously on THIS thread, so the sink
//! closure runs here too — a plain `&mut` capture suffices, no channel needed.

#[allow(unused_imports)]
use crate::common;

use std::io::Write;
use std::ops::ControlFlow;
use std::time::Duration;

use common::LoopbackServer;
use openapp_net::{fetch_streaming_blocking, NetError, Request};

const KIB: usize = 1024;
const MIB: u64 = 1024 * 1024;

/// Build a `file://` URL for an absolute path.
fn file_url(path: &std::path::Path) -> String {
    url::Url::from_file_path(path)
        .expect("absolute path -> file url")
        .to_string()
}

/// A body larger than the 64 KiB read buffer must reach the sink in ≥2 calls,
/// and the concatenated chunks must reconstruct it exactly. This is what
/// distinguishes a real stream from a buffer-then-replay-once fallback.
#[test]
fn stream_delivers_body_in_multiple_chunks() {
    let body: Vec<u8> = (0..200 * KIB).map(|i| (i % 251) as u8).collect();
    let server =
        LoopbackServer::canned(200, &[("content-type", "application/octet-stream")], &body);

    let mut got: Vec<u8> = Vec::new();
    let mut chunk_count = 0usize;
    let outcome = fetch_streaming_blocking(&Request::get(server.base_url()), |chunk| {
        chunk_count += 1;
        got.extend_from_slice(chunk);
        ControlFlow::Continue(())
    })
    .expect("streamed transfer completes");

    assert_eq!(outcome.status(), 200);
    assert!(outcome.is_success());
    assert_eq!(
        outcome.header("content-type"),
        Some("application/octet-stream")
    );
    assert_eq!(outcome.bytes_streamed(), body.len() as u64);
    assert_eq!(got, body, "concatenated chunks must reconstruct the body");
    assert!(
        chunk_count >= 2,
        "a >64 KiB body must arrive incrementally, got {chunk_count} chunk(s)"
    );
}

/// The cap is enforced DURING the stream: the sink never receives more than the
/// cap, the call returns `TooLarge`, and (band-aid-immune) the server observes
/// the connection dropped before it finished writing.
#[test]
fn stream_cap_truncates_and_drops_the_connection() {
    let total = 8 * MIB; // advertised + streamed by the server
    let cap = 256 * KIB as u64;
    let server = LoopbackServer::oversend(total);

    let mut delivered: u64 = 0;
    let result = fetch_streaming_blocking(
        &Request::get(server.base_url()).max_response_bytes(cap),
        |chunk| {
            delivered += chunk.len() as u64;
            ControlFlow::Continue(())
        },
    );

    assert!(
        matches!(result, Err(NetError::TooLarge { limit }) if limit == cap),
        "expected TooLarge {{ limit: {cap} }}, got {result:?}"
    );
    assert!(
        delivered > 0,
        "some bytes must have streamed before the cap"
    );
    assert!(
        delivered <= cap,
        "the sink must NEVER receive more than the cap ({delivered} > {cap})"
    );

    let state = server.wait_over_send_settled(Duration::from_secs(5));
    assert!(
        state.broken_pipe_observed,
        "the connection must be torn down mid-stream"
    );
    assert!(
        !state.finished,
        "the peer must not finish writing (no buffer-then-check)"
    );
    assert!(
        state.bytes_written < total,
        "the peer must be cut off before finishing ({} of {total})",
        state.bytes_written
    );
}

/// A `ControlFlow::Break` from the sink stops the stream early: the call
/// resolves `Ok` (an early stop is not an error), fewer than the whole body is
/// delivered, and `bytes_streamed` reports exactly what the sink accepted.
#[test]
fn stream_sink_break_stops_early() {
    let body: Vec<u8> = vec![7u8; 200 * KIB];
    let server = LoopbackServer::canned(200, &[], &body);

    let mut delivered: u64 = 0;
    let outcome = fetch_streaming_blocking(&Request::get(server.base_url()), |chunk| {
        delivered += chunk.len() as u64;
        ControlFlow::Break(()) // stop after the very first chunk
    })
    .expect("an early stop is a clean Ok, not an error");

    assert_eq!(outcome.status(), 200);
    assert!(
        delivered < body.len() as u64,
        "Break after the first chunk must stop before the whole body ({delivered} of {})",
        body.len()
    );
    assert_eq!(
        outcome.bytes_streamed(),
        delivered,
        "bytes_streamed reflects only what the sink accepted"
    );
}

/// A completed non-2xx exchange still streams as `Ok(StreamOutcome)` — status is
/// application logic, not a transport error (§13.5 decision 2).
#[test]
fn stream_non2xx_resolves_ok_with_status() {
    let server = LoopbackServer::canned(404, &[], b"nope");

    let outcome = fetch_streaming_blocking(&Request::get(server.base_url()), |_chunk| {
        ControlFlow::Continue(())
    })
    .expect("a 404 is a completed exchange, not a transport error");

    assert_eq!(outcome.status(), 404);
    assert!(!outcome.is_success());
    assert_eq!(outcome.bytes_streamed(), 4);
}

/// `file://` streams uniformly with http (§13.5 decision 5): a large local file
/// is delivered in chunks with status 200 and the right total.
#[test]
fn stream_file_scheme_delivers_chunks() {
    let mut f = tempfile::NamedTempFile::new().expect("temp file");
    let payload: Vec<u8> = (0..150 * KIB).map(|i| (i % 256) as u8).collect();
    f.write_all(&payload).expect("write temp bytes");
    let url = file_url(f.path());

    let mut got: Vec<u8> = Vec::new();
    let mut chunk_count = 0usize;
    let outcome = fetch_streaming_blocking(&Request::get(url), |chunk| {
        chunk_count += 1;
        got.extend_from_slice(chunk);
        ControlFlow::Continue(())
    })
    .expect("file:// stream must succeed");

    assert_eq!(outcome.status(), 200);
    assert_eq!(outcome.bytes_streamed(), payload.len() as u64);
    assert_eq!(got, payload);
    assert!(
        chunk_count >= 2,
        "a >64 KiB file must stream incrementally, got {chunk_count} chunk(s)"
    );
}

/// A `file://` stream honors the `max_response_bytes` cap, mapping to `TooLarge`
/// without delivering the whole file.
#[test]
fn stream_file_scheme_respects_cap() {
    let mut f = tempfile::NamedTempFile::new().expect("temp file");
    f.write_all(&vec![0u8; 300 * KIB])
        .expect("write temp bytes");
    let url = file_url(f.path());
    let cap = 128 * KIB as u64;

    let mut delivered: u64 = 0;
    let result = fetch_streaming_blocking(&Request::get(url).max_response_bytes(cap), |chunk| {
        delivered += chunk.len() as u64;
        ControlFlow::Continue(())
    });

    assert!(
        matches!(result, Err(NetError::TooLarge { limit }) if limit == cap),
        "expected TooLarge {{ limit: {cap} }}, got {result:?}"
    );
    assert!(
        delivered <= cap,
        "the sink must never receive more than the cap ({delivered} > {cap})"
    );
}
