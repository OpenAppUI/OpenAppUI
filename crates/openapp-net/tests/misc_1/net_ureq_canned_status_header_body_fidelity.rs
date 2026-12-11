//! Happy-path fidelity: the bundled `ureq` transport transfers a completed
//! exchange's status, headers, and body verbatim into an owned `Response`.
//!
//! Drives the synchronous `fetch_blocking` path against a `127.0.0.1` loopback
//! server — no spawner, no async runtime, no external socket (R4).
#[allow(unused_imports)]
use crate::common;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, Request};

#[test]
fn canned_status_header_body_are_transferred_verbatim() {
    let server = LoopbackServer::canned(201, &[("X-Trace", "abc")], b"hello");
    let req = Request::get(server.base_url());

    let resp = fetch_blocking(&req).expect("a completed exchange resolves Ok");

    assert_eq!(resp.status(), 201, "status line must round-trip");
    assert_eq!(
        resp.header("x-trace"),
        Some("abc"),
        "the response header must be transferred into the owned map"
    );
    assert_eq!(resp.body(), b"hello", "the body bytes must round-trip");
}
