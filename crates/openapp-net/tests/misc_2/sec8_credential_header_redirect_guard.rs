//! SEC-8 · the credential-header redirect guard.
//!
//! THE HAZARD. `Request::header` lets a caller attach an arbitrary header —
//! including a credential (`x-api-key`, `x-auth-token`, a bearer token in a
//! non-standard header). The bundled `ureq` transport follows redirects up to the
//! request's `redirect_limit` and REPLAYS every caller header verbatim on each
//! hop. ureq's own redirect scrubber removes only `Authorization` / `Cookie` /
//! `Content-Length` (`ureq-proto` `client/redirect.rs`), so a custom credential
//! header survives — and on a host-changing hop the caller's secret is handed to
//! a foreign origin. ureq exposes no per-hop header hook, so the transport cannot
//! strip the header mid-chain.
//!
//! THE GUARD (owns zero credential-classification). A request that carries ANY
//! caller header does not auto-follow redirects — `effective_redirect_limit`
//! caps it at 0, and `max_redirects_will_error(false)` returns the `3xx` as `Ok`
//! for the caller to act on. The transport cannot tell a credential header from
//! an innocuous one, and a name-denylist that misses one leaks silently, so any
//! header makes the request credential-sensitive. A HEADER-FREE request carries
//! nothing to leak (only the IP the peer sees regardless), so it keeps following
//! redirects normally — this is what preserves run-of-the-mill image loading
//! through cross-origin CDN redirects.
//!
//! WITNESS SHAPE. A hermetic same-authority `307` probe: any dialed path but
//! `/sink` returns a `307` to `/sink`, and `/sink` records the headers it
//! received. A GET is followed on a `307` (a GET has no body to replay), so
//! WITHOUT the guard the credential reaches `/sink` — the RED this test pins.
//! The guard is host-AGNOSTIC (it suppresses following any redirect while a
//! header is present, not only a cross-host one), so a same-authority hop is a
//! reliable witness of it and avoids the `localhost`↔`::1` resolution flake a
//! genuinely-cross-host loopback probe would carry; the real-world cross-origin
//! leak is a strict subset the same guard also blocks.
#[allow(unused_imports)]
use crate::common;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, Request};

/// A header-bearing request must NOT auto-follow the redirect, so the credential
/// never reaches the redirect target.
#[test]
fn header_bearing_request_does_not_follow_redirect_or_forward_the_credential() {
    let server = LoopbackServer::cross_host_redirect_to_sink();

    // A GET carrying a credential header. Default `redirect_limit` is 10; ureq
    // follows a 307 for a GET and forwards every custom header, so absent the
    // SEC-8 guard this key lands at `/sink`.
    let req =
        Request::get(format!("{}/source", server.base_url())).header("x-api-key", "sk-live-SECRET");

    let resp = fetch_blocking(&req).expect("a capped redirect is a completed exchange → Ok");

    // (1) Not followed: the 307 itself is returned (pre-guard this is the sink's
    //     200), with its Location for the caller to act on deliberately.
    assert_eq!(
        resp.status(),
        307,
        "a header-bearing request must NOT auto-follow the redirect"
    );
    assert!(
        resp.header("location").is_some(),
        "the unfollowed 307 carries its Location"
    );

    // (2) The redirect target was never dialed at all.
    let sink = server.sink_headers();
    assert!(
        sink.is_none(),
        "the redirect target must never be reached while a header is present; it saw: {sink:?}"
    );

    // (3) The security invariant, asserted directly and case-insensitively: the
    //     credential header never reached the target under any name-casing. (Held
    //     trivially once (2) holds; belt-and-suspenders against a future change
    //     that lets the target be reached but expects it scrubbed.)
    if let Some(headers) = sink {
        assert!(
            !headers.iter().any(|(k, _)| k == "x-api-key"),
            "the credential header must never be forwarded to a redirect target"
        );
    }
}

/// The guard is scoped to header presence — a header-free request (the
/// run-of-the-mill image-load case) carries no credential and MUST keep
/// following redirects, so it lands on the target. This pins the guard to
/// header-presence: it is not a blanket redirect refusal.
#[test]
fn header_free_request_still_follows_the_redirect() {
    let server = LoopbackServer::cross_host_redirect_to_sink();

    let req = Request::get(format!("{}/source", server.base_url())); // no header

    let resp = fetch_blocking(&req).expect("a header-free redirect follows to completion");

    assert_eq!(
        resp.status(),
        200,
        "a header-free request follows the redirect to the sink"
    );
    assert_eq!(
        resp.body(),
        b"reached-sink",
        "it lands on the redirect target's body"
    );
    assert!(
        server.sink_headers().is_some(),
        "the header-free request actually reached the redirect target"
    );
}
