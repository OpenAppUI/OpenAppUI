//! K2 — the BUFFERED `fetch` path honors the per-phase timeout knobs.
//!
//! The phased timeouts ([`Request::timeout_connect`] /
//! [`timeout_recv_response`](Request::timeout_recv_response) /
//! [`timeout_recv_body`](Request::timeout_recv_body)) were documented as
//! "STREAMING-ONLY" — silently ignored on the buffered `fetch`/`fetch_blocking`
//! path, so setting `timeout_recv_response(500ms)` LOOKED effective and was not.
//! These witnesses pin that the buffered arm now ALSO applies the knobs the
//! request carries, composing with (never extending) the whole-transfer
//! `timeout` deadline, and that a fired phase deadline still classifies as
//! [`NetError::Timeout`].
//!
//! Real ureq transport, hermetic loopback servers (mirrors the
//! `net_ureq_timeout_stalling_server` / `net_ureq_connect_unroutable_port`
//! idioms). Timing ceilings are generous (< 3 s vs a 6 s whole-transfer
//! deadline) — no flaky tight bounds.
#[allow(unused_imports)]
use crate::common;

use std::net::TcpListener;
use std::time::{Duration, Instant};

use common::LoopbackServer;
use openapp_net::{fetch_blocking, NetError, Request};

/// RESPONSE-PHASE (the load-bearing witness). A stalling server accepts the
/// request and then holds far past every deadline without writing a single
/// byte of the status line. The buffered request sets a 6 s whole-transfer
/// deadline AND a 500 ms `timeout_recv_response`.
///
/// AT HEAD the phase knob is ignored, so only the 6 s `timeout_global` bounds
/// the header wait → the error lands at ≈ 6 s (RED against the `< 3 s` ceiling).
/// After the fix the 500 ms header deadline fires first → ≈ 0.5 s.
///
/// Band-aid-immune on two axes: `elapsed < 3 s` (the phase deadline MUST fire,
/// not the whole-transfer one) AND `NetError::Timeout` (the fired phase deadline
/// keeps its classification, not a generic transport error).
#[test]
fn buffered_recv_response_timeout_fires_before_whole_transfer_deadline() {
    // Hold longer than the 6 s whole-transfer deadline so that AT HEAD the
    // whole-transfer deadline — not the server's eventual write — is what bounds
    // the call, making the RED elapsed a clean ≈ 6 s.
    let server = LoopbackServer::stall(Duration::from_secs(30));
    let req = Request::get(server.base_url())
        .timeout(Duration::from_secs(6))
        .timeout_recv_response(Duration::from_millis(500));

    let start = Instant::now();
    let err =
        fetch_blocking(&req).expect_err("no headers ever arrive; the transfer cannot complete");
    let elapsed = start.elapsed();

    assert!(
        matches!(err, NetError::Timeout),
        "a fired recv-response deadline must classify as Timeout, got {err:?}"
    );
    assert!(
        elapsed < Duration::from_secs(3),
        "the 500 ms recv-response deadline must abort the header wait, not the 6 s whole-transfer deadline; took {elapsed:?}"
    );
}

/// CONNECT-PHASE. A `127.0.0.1` port with no listener (the connect-refusal
/// idiom) with a 6 s whole-transfer deadline AND a 500 ms `timeout_connect`.
///
/// The OS refuses a closed loopback port immediately, so the connect fails fast
/// regardless of the knob — this is GREEN_COVERAGE at HEAD (it pins that setting
/// `timeout_connect` on the buffered path does not break or slow a normal
/// connect failure, and that the classification is the transport's connect/
/// timeout class, never a generic `Io`). The `< 3 s` ceiling still guards
/// against a regression that would let a bounded connect hang out to the 6 s
/// whole-transfer deadline.
#[test]
fn buffered_connect_timeout_does_not_extend_a_refused_connect() {
    // Reserve then free an ephemeral 127.0.0.1 port: a deterministic refusal.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral");
    let addr = listener.local_addr().expect("local_addr");
    drop(listener);
    let url = format!("http://{addr}/");

    let req = Request::get(url)
        .timeout(Duration::from_secs(6))
        .timeout_connect(Duration::from_millis(500));

    let start = Instant::now();
    let err = fetch_blocking(&req).expect_err("an unroutable port cannot complete");
    let elapsed = start.elapsed();

    assert!(
        matches!(err, NetError::Connect { .. } | NetError::Timeout),
        "a bounded connect that never establishes must classify as Connect or Timeout, got {err:?}"
    );
    assert!(
        elapsed < Duration::from_secs(3),
        "a bounded connect failure must not linger to the 6 s whole-transfer deadline; took {elapsed:?}"
    );
}

/// GLOBAL-STILL-BINDS. A stalling server with a 500 ms whole-transfer `timeout`
/// and NO phased knobs → `Timeout` ≈ 0.5 s. Pins that the buffered default
/// regime (the whole-transfer deadline as the only bound) is unchanged: adding
/// the phased-knob arm must not disturb a request that sets none of them.
#[test]
fn buffered_whole_transfer_deadline_still_binds_without_phase_knobs() {
    let server = LoopbackServer::stall(Duration::from_secs(30));
    let req = Request::get(server.base_url()).timeout(Duration::from_millis(500));

    let start = Instant::now();
    let err = fetch_blocking(&req).expect_err("a stalled transfer cannot complete");
    let elapsed = start.elapsed();

    assert!(
        matches!(err, NetError::Timeout),
        "the whole-transfer deadline must still map to Timeout, got {err:?}"
    );
    assert!(
        elapsed < Duration::from_secs(3),
        "the 500 ms whole-transfer deadline must fire (default regime unchanged); took {elapsed:?}"
    );
}
