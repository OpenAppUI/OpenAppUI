//! Redirect follow + refusal. Three properties:
//!   1. the default limit (10) follows a 3-hop `302` chain to the final `200`;
//!   2. `redirect_limit(0)` does not follow at all — it returns the first `302`;
//!   3. a NON-zero cap that is exceeded returns the last `302` as a COMPLETED
//!      exchange (`Ok`), not an error.
//!
//! Property 3 pins `max_redirects_will_error(false)`. ureq 3.3.0's internal
//! `max_redirects_do_error()` is `max_redirects > 0 && max_redirects_will_error`
//! (config.rs:203), so it can only fire for a NON-zero cap; the default
//! `will_error = true` turns exceeding the cap into `Err(TooManyRedirects)`. Per
//! §13.5 decision 2 a 3xx we choose not to follow is a completed exchange, so the
//! transport sets `will_error(false)` and the capped hop returns as `Ok`.
#[allow(unused_imports)]
use crate::common;

use common::LoopbackServer;
use openapp_net::{fetch_blocking, Request};

#[test]
fn default_limit_follows_the_chain_to_the_final_200() {
    let server = LoopbackServer::redirect_chain(3);
    let req = Request::get(server.base_url()); // default redirect_limit = 10

    let resp = fetch_blocking(&req).expect("following the chain completes");

    assert_eq!(resp.status(), 200, "the final hop is a 200");
    assert_eq!(resp.body(), b"final", "the sentinel body of the last hop");
}

#[test]
fn limit_zero_returns_the_302_without_following() {
    let server = LoopbackServer::redirect_chain(3);
    let req = Request::get(server.base_url()).redirect_limit(0);

    let resp = fetch_blocking(&req).expect("a refused redirect is a completed exchange → Ok");

    assert_eq!(
        resp.status(),
        302,
        "the first hop's 302 is returned, unfollowed"
    );
    assert!(
        resp.header("location").is_some(),
        "the 3xx carries its Location header (not followed)"
    );
}

#[test]
fn exceeding_a_nonzero_cap_returns_the_last_302_as_ok() {
    // A 3-hop chain with a cap of 2: ureq follows 2 hops, then the cap is hit
    // while `max_redirects > 0` — the case where `max_redirects_will_error`
    // decides between `Err(TooManyRedirects)` (default) and `Ok(302)` (ours).
    let server = LoopbackServer::redirect_chain(3);
    let req = Request::get(server.base_url()).redirect_limit(2);

    let resp = fetch_blocking(&req).expect("exceeding a non-zero cap is a completed exchange → Ok");

    assert_eq!(
        resp.status(),
        302,
        "the hop at the cap is returned as a completed exchange, not an error"
    );
    assert!(
        resp.header("location").is_some(),
        "the capped 3xx carries its Location header"
    );
}
