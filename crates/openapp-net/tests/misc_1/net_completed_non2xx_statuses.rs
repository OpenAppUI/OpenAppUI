//! Phase 7.4 · covA — completed non-2xx exchanges resolve `Ok(Response)` with
//! the real status (ARCHITECTURE.md §13.5 decision 2), extending the 404 witness
//! (`net_ureq_404_resolves_ok.rs`) across the rest of the status surface.
//!
//! A completed HTTP exchange is application logic, not a transport failure, so a
//! `500`, a `204` (a 2xx with an empty body), and a `301` we choose NOT to follow
//! all come back `Ok` with their real status — never a `NetError`. Each is served by the
//! `127.0.0.1` loopback canned responder over the synchronous `fetch_blocking`
//! path — no spawner, no async runtime, no external socket (R4).
#[allow(unused_imports)]
use crate::common;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, Request};

#[test]
fn a_500_is_a_completed_exchange_with_its_body() {
    let server = LoopbackServer::canned(500, &[], b"boom");
    let resp = fetch_blocking(&Request::get(server.base_url()))
        .expect("a 500 is a completed exchange → Ok");

    assert_eq!(resp.status(), 500, "the 5xx status round-trips");
    assert!(!resp.is_success(), "500 is not in the 2xx success range");
    assert_eq!(resp.body(), b"boom", "the error body is still delivered");
}

#[test]
fn a_204_no_content_is_ok_with_an_empty_body() {
    let server = LoopbackServer::canned(204, &[], b"");
    let resp = fetch_blocking(&Request::get(server.base_url()))
        .expect("a 204 is a completed exchange → Ok");

    assert_eq!(resp.status(), 204, "the 204 status round-trips");
    assert!(
        resp.is_success(),
        "204 No Content IS in the 2xx success range",
    );
    assert!(
        resp.body().is_empty(),
        "a 204 No Content delivers an empty body, got {:?}",
        resp.body(),
    );
}

#[test]
fn a_301_we_do_not_follow_returns_the_redirect_as_ok() {
    // The canned responder serves the SAME 301 on every path, so a followed
    // redirect would loop forever / never terminate hermetically — `redirect_limit(0)`
    // means "do not follow", so the first 301 is returned as a completed exchange
    // (its `Location` never dialed). This keeps the test hermetic AND pins that an
    // unfollowed 3xx is `Ok`, not `Err`.
    let server = LoopbackServer::canned(301, &[("Location", "/moved-elsewhere")], b"moved");
    let resp = fetch_blocking(&Request::get(server.base_url()).redirect_limit(0))
        .expect("an unfollowed 301 is a completed exchange → Ok");

    assert_eq!(resp.status(), 301, "the unfollowed 301 status round-trips");
    assert!(!resp.is_success(), "301 is not in the 2xx success range");
    assert_eq!(
        resp.header("location"),
        Some("/moved-elsewhere"),
        "the 3xx carries its Location header (not followed)",
    );
    assert_eq!(resp.body(), b"moved", "the 3xx body is still delivered");
}
