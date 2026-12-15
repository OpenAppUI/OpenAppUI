//! `NetError::Timeout`: a stalling peer trips the whole-transfer deadline
//! (`Request::timeout` → ureq `timeout_global`), and the abort lands NEAR the
//! deadline — not at the peer's eventual stream end.
//!
//! The server accepts, reads the request, then holds 4 s before writing
//! anything. With a 250 ms request timeout the fetch must return an error well
//! within a generous window (< 2 s) — proving the deadline aborted the read,
//! rather than the call blocking for the full 4 s hold.
#[allow(unused_imports)]
use crate::common;

use std::time::{Duration, Instant};

use common::LoopbackServer;
use openapp_net::{fetch_blocking, NetError, Request};

#[test]
fn a_stalling_peer_aborts_near_the_deadline() {
    let server = LoopbackServer::stall(Duration::from_secs(4));
    let req = Request::get(server.base_url()).timeout(Duration::from_millis(250));

    let start = Instant::now();
    let err = fetch_blocking(&req).expect_err("a stalled transfer cannot complete");
    let elapsed = start.elapsed();

    assert!(
        matches!(err, NetError::Timeout),
        "a stalled read must map to Timeout, got {err:?}"
    );
    // 250 ms deadline, 4 s server hold: a < 2 s window proves the deadline
    // fired (≈8× the deadline, still far below the 4 s stream end) while
    // absorbing CI scheduling variance.
    assert!(
        elapsed < Duration::from_secs(2),
        "abort must land near the 250 ms deadline, not the 4 s hold; took {elapsed:?}"
    );
}
