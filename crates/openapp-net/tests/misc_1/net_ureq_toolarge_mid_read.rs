//! `NetError::TooLarge`, band-aid-immune (the marquee arm). ARCHITECTURE.md
//! §13.5 decision 8: the response cap is enforced DURING the read — never
//! buffer-then-check.
//!
//! The server advertises a 64 MiB `Content-Length` and streams filler. The
//! client caps at 1 MiB. Two observables:
//!   A. the fetch returns `Err(TooLarge { limit: 1 MiB })`; and
//!   B. (band-aid-immune) the SERVER records that the connection dropped BEFORE
//!      it finished writing — `bytes_written < total` and a broken pipe was
//!      seen. A client that buffers the whole body before checking would let the
//!      peer finish (Observable B fails), even if it returns the right error.
#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, NetError, Request};

const MIB: u64 = 1024 * 1024;

#[test]
fn the_cap_drops_the_connection_mid_read() {
    let total = 64 * MIB;
    let cap = MIB;
    let server = LoopbackServer::oversend(total);
    let req = Request::get(server.base_url()).max_response_bytes(cap);

    let result = fetch_blocking(&req);

    // Observable A — the right error, with the configured cap echoed back.
    assert!(
        matches!(result, Err(NetError::TooLarge { limit }) if limit == cap),
        "expected TooLarge {{ limit: {cap} }}, got {result:?}"
    );

    // Observable B — the connection was torn down mid-stream. A real,
    // cross-thread byte counter proves the peer did NOT finish writing.
    let state = server.wait_over_send_settled(Duration::from_secs(5));
    assert!(
        state.bytes_written < total,
        "the peer must be cut off before finishing ({} of {total} bytes)",
        state.bytes_written
    );
    assert!(
        state.broken_pipe_observed,
        "the server must observe the peer dropping the connection mid-stream"
    );
    assert!(
        !state.finished,
        "the server must NOT have written the full body (buffer-then-check leak)"
    );
}
