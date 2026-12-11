//! K1 — `RetryPolicy::allow_non_idempotent()`: the per-`Request` opt-in that lets
//! a NON-idempotent method (POST/PUT/…) be retried on a transient failure.
//!
//! Consumer-driven (the CoWriter port): an LLM Messages POST is exactly the
//! transfer that most wants retry on a 529/timeout, but the BINDING conservative
//! default is idempotent-only, so `RetryPolicy::bounded(2)` on a POST is SILENTLY
//! INERT. `allow_non_idempotent()` is the caller's explicit opt-in to own the
//! double-apply hazard (a network-indeterminate `Timeout` may retry a POST the
//! server already executed).
//!
//! ── RED at HEAD (source-presence / compile-gap) ──────────────────────────────
//! `RetryPolicy::allow_non_idempotent` does not exist at HEAD, so this target
//! fails to COMPILE (E0599 on the method call). Per this repo's idiom a
//! compile-gap RED is the correct RED for genuinely-new API when the observable is
//! real once the API lands. The moment K1 adds the consuming builder, this file
//! compiles and both arms are assertion-meaningful.
//!
//! ── Band-aid-immune observables ──────────────────────────────────────────────
//! Both arms drive the REAL retry loop through `fetch_blocking` over a
//! `test_support::MockClient` (K6) and read the mock's REQUEST-RECORDING LOG — the
//! count of executes is a real work log of the production loop's iterations, never
//! a flag/trace/return-value proxy.
//!   * OPT-IN: canned `[529, 529, 200]`, `POST.retry(bounded(2).allow_non_idempotent())`
//!     → final `Ok(200)`, EXACTLY 3 executes, and all three recorded requests
//!     carry the byte-identical POST body (the replay is not corrupted).
//!   * NO-OPT-IN PIN: same queue, `POST.retry(bounded(2))` WITHOUT the opt-in →
//!     EXACTLY 1 execute, final `Ok(529)`. Pins the conservative default forever:
//!     a POST is not retried unless the caller explicitly opts in.
//!
//! ── AP#18 revert-replay ──────────────────────────────────────────────────────
//! After GREEN, revert `allow_non_idempotent`'s body to a no-op (return `self`
//! unchanged) → the OPT-IN arm re-REDs (1 execute, `Ok(529)`), because the loop's
//! `idempotent_only` guard then still bars the POST retry. Restore → GREEN.
//!
//! ── DO NOT ───────────────────────────────────────────────────────────────────
//! DO NOT delete, `#[ignore]`, comment out, or weaken/invert the assertions.
//!
//! Hermetic: an injected `MockClient` only (no `TcpListener`, no `ureq`, no
//! external net). The canned 529s carry `Retry-After: 0`, which REPLACES the
//! computed backoff, so the loop sleeps zero — no wall-clock wait. nextest runs
//! one process per test, so each `#[test]`'s process-global `install_http_client`
//! lands in a fresh, first-install-wins slot.

use std::sync::Arc;

use openapp_net::test_support::MockClient;
use openapp_net::{fetch_blocking, Request, RetryPolicy};

/// A canned `529 + Retry-After: 0` response — Anthropic-style overloaded, in the
/// 5xx transient class, with zero backoff so the retry loop is wall-clock-free.
fn canned_529() -> (u16, Vec<(String, String)>, Vec<u8>) {
    (
        529,
        vec![("Retry-After".to_string(), "0".to_string())],
        b"overloaded".to_vec(),
    )
}

/// OPT-IN: `allow_non_idempotent()` lets a POST be retried on a transient 529,
/// recovering to 200 in EXACTLY 3 executes, and the retried POST body is
/// byte-identical each time (the replay is faithful).
#[test]
fn allow_non_idempotent_retries_a_post_and_replays_the_body() {
    const BODY: &[u8] = br#"{"model":"claude","messages":[{"role":"user","content":"hi"}]}"#;

    let mock = MockClient::new();
    let (s, h, b) = canned_529();
    mock.push_response(s, h.clone(), b.clone());
    mock.push_response(s, h, b);
    mock.push_response(200, Vec::new(), b"ok".to_vec());
    let _ = openapp_net::install_http_client(Arc::new(mock.clone()));

    let resp = fetch_blocking(
        &Request::post("http://llm.invalid/v1/messages")
            .body(BODY.to_vec())
            .retry(RetryPolicy::bounded(2).allow_non_idempotent()),
    )
    .expect("the transient 529s recover to a 200 once retries are opted in");

    assert_eq!(
        resp.status(),
        200,
        "allow_non_idempotent() must let the POST retry past the 529s to the 200"
    );

    let recorded = mock.recorded();
    assert_eq!(
        recorded.len(),
        3,
        "the opted-in POST must execute EXACTLY 3 times (1 + 2 extra), not be silently inert; \
         got {} executes",
        recorded.len()
    );
    for (i, rec) in recorded.iter().enumerate() {
        assert_eq!(
            rec.body, BODY,
            "every retried POST must replay the byte-identical body (execute #{i})"
        );
    }
}

/// NO-OPT-IN PIN (conservative default forever): the SAME canned queue, a POST
/// with `bounded(2)` but WITHOUT `allow_non_idempotent()` → the POST is
/// non-idempotent, so it executes EXACTLY ONCE and the un-retried 529 is returned
/// as-is. A loop that retried on budget alone (ignoring the method) would drive
/// this to 3 → RED.
#[test]
fn a_post_without_opt_in_is_not_retried() {
    let mock = MockClient::new();
    let (s, h, b) = canned_529();
    mock.push_response(s, h.clone(), b.clone());
    mock.push_response(s, h, b);
    mock.push_response(200, Vec::new(), b"ok".to_vec());
    let _ = openapp_net::install_http_client(Arc::new(mock.clone()));

    let resp = fetch_blocking(
        &Request::post("http://llm.invalid/v1/messages")
            .body(b"{}".to_vec())
            .retry(RetryPolicy::bounded(2)),
    )
    .expect("a completed 529 POST exchange is still Ok transport-wise");

    assert_eq!(
        resp.status(),
        529,
        "without allow_non_idempotent() the POST 529 is returned un-retried"
    );
    assert_eq!(
        mock.recorded().len(),
        1,
        "a non-idempotent POST without the opt-in must execute EXACTLY ONCE — bounded(2) is \
         silently inert on a POST by the BINDING conservative default"
    );
}
