//! SEC-3 GREEN mutation-guard — the "http stays permissive" half of redirect
//! hardening (phase7.4-security, entry SEC-3).
//!
//! ================= INTENTIONAL GREEN MUTATION-GUARD (is_red = false) =========
//! This witness is GREEN today AND stays GREEN after SEC-3 lands. It is NOT an
//! "EXPECTED TO FAIL" red — it is a permanent, band-aid-immune guard that pins
//! the SCHEME-CONDITIONING of ureq's `https_only`, so the SEC-3 downgrade fix
//! cannot be shipped as an over-broad `https_only(true)` that breaks every
//! `http://` dev server.
//!
//! WHAT SEC-3 DOES (the sibling RED half, W1 source-presence + W2 behavioral,
//! lives elsewhere): in `UreqClient::execute` the `Config::builder()` chain at
//!   crates/openapp-net/src/ureq_client.rs:127-137
//! gains one call `.https_only(is_https)` where `is_https` is computed from the
//! request URL scheme (`url::Url::parse(url).map(|u| u.scheme() == "https")
//! .unwrap_or(false)`). That flips ureq's inherited default `https_only=false`
//! → `true` ONLY for https-origin requests, so a 3xx that would downgrade to
//! `http://` trips ureq's per-hop guard (run.rs:149,
//! `if config.https_only() && uri.scheme() != HTTPS`) → `Error::RequireHttpsOnly`
//! BEFORE connect(). http-origin requests keep `https_only=false`.
//!
//! WHY THIS IS THE GUARD (the mutation it catches): the single most likely
//! mis-implementation is to set `.https_only(true)` UNCONDITIONALLY (dropping
//! the scheme-conditioning). Under that mutation ureq's run.rs:149 guard fires
//! on the FIRST http hop — including the initial `http://127.0.0.1` request to a
//! plain-http loopback — yielding `Err(RequireHttpsOnly)` and turning BOTH arms
//! below RED. Under the CORRECT scheme-conditioned wiring, an http origin keeps
//! `https_only=false`, so the plain-http single hop AND the plain-http redirect
//! chain still resolve `Ok(200)` with the real sentinel body. Thus this test
//! band-aid-immunely pins "https_only is conditioned on the origin scheme, not
//! forced on http."
//!
//! BAND-AID IMMUNITY (AP#15): both arms drive the REAL `fetch_blocking` →
//! `UreqClient::execute` path over a `127.0.0.1` `LoopbackServer` (hermetic, R4 —
//! no external host) and assert the genuine DOWNSTREAM observable: an
//! `Ok(Response)` with status 200 and the real body bytes. Never a return-value
//! proxy, a source-string grep, or a trace field.
//!
//! MUTATION → RED (AP#18-style, inverted for a green guard): apply the over-broad
//! `.https_only(true)` (unconditional) mutation in `UreqClient::execute` and this
//! file goes RED at both `expect(...)` sites (the http loopback fetch returns
//! `Err(RequireHttpsOnly)` instead of `Ok`). Reverting to the scheme-conditioned
//! `.https_only(is_https)` re-GREENs it. That RED-under-mutation / GREEN-under-
//! -correct-wiring pair is the guard's proof-of-load.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken it to a plain
//! `.is_ok()` (the status + body assertions are the load-bearing observable).
//! It is a permanent regression fence, not a transient red to be cleaned up.
//!
//! Registry: docs/build/phase7.4-security/INDEX.md
//! ($WORKTREE/docs/build/phase7.4-security/INDEX.md)
#[allow(unused_imports)]
use crate::common;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, Request};

/// A single plain-`http` hop must remain fetchable. Under the CORRECT
/// scheme-conditioned SEC-3 the http origin keeps `https_only=false`, so the
/// exchange completes `Ok(200)` with the real body. Under an over-broad
/// unconditional `https_only(true)` the initial `http://127.0.0.1` request trips
/// ureq's run.rs:149 guard → `Err(RequireHttpsOnly)` and this assertion goes RED.
#[test]
fn http_origin_single_hop_stays_permissive_returns_ok_200() {
    let server = LoopbackServer::canned(200, &[("X-Sec3", "permissive")], b"sentinel-body");
    let req = Request::get(server.base_url());

    let resp = fetch_blocking(&req).expect(
        "a plain-http origin must stay fetchable: SEC-3 must NOT force https_only on http \
         (an unconditional https_only(true) would trip RequireHttpsOnly on the http hop here)",
    );

    // Genuine downstream Response observable — not a return-value/source proxy.
    assert_eq!(
        resp.status(),
        200,
        "the plain-http exchange completes with 200"
    );
    assert_eq!(
        resp.body(),
        b"sentinel-body",
        "the real sentinel body round-trips over the permissive http path"
    );
}

/// A plain-`http` redirect chain (2 × 302 → 200) must still follow to the final
/// `200`. This is the sharper half: even if a mis-fix argued "https_only only
/// bites on downgrade", an unconditional `https_only(true)` here bites on the
/// FIRST http hop (the initial request is already `http://`), so the whole chain
/// fails. Correct SEC-3 keeps the http origin permissive and follows the chain.
#[test]
fn http_origin_redirect_chain_stays_permissive_returns_ok_200() {
    let server = LoopbackServer::redirect_chain(2);
    let req = Request::get(server.base_url()); // default redirect_limit = 10

    let resp = fetch_blocking(&req).expect(
        "a plain-http redirect chain must still follow to the final 200: SEC-3 must condition \
         https_only on the https origin scheme, never force it on an http-origin request",
    );

    // Genuine downstream Response observable — the loopback chain's 200 sentinel.
    assert_eq!(resp.status(), 200, "the final hop of the http chain is 200");
    assert_eq!(
        resp.body(),
        b"final",
        "the redirect_chain sentinel body arrives over the permissive http path"
    );
}
