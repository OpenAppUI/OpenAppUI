//! INTENTIONAL RED — bounded, conservative transient retry (phase7.4-security,
//! entry SEC-6, GAP A).
//!
//! EXPECTED TO FAIL until phase7.4-security SEC-6 lands the `run_with_retry`
//! loop in `fetch_blocking`'s http/https arm + the `RetryPolicy` on `Request`.
//!
//! ── Gap (re-derived on this tree) ────────────────────────────────────────────
//!   * crates/openapp-net/src/lib.rs:130-132 — the http/https arm is a SINGLE
//!     `client::resolve_client().ok_or(NetError::NoClient)?.execute(request)`.
//!     There is NO retry loop anywhere above (or below) the `HttpClient` seam.
//!   * crates/openapp-net/src/request.rs — `Request` carries no retry field
//!     (fields 72-81), no `retry(...)` builder (builders end at `user_agent`
//!     142-145), no `retry_policy()` accessor (accessors end at `user_agent_str`
//!     183-185), and `Request::new` inits none (96-107).
//!   * `grep -riE 'RetryPolicy|retry|backoff|Retry-After' crates/openapp-net/src`
//!     = NONE — there is no `retry.rs` module and no backoff helper yet.
//! So a transient failure (a 503, a wifi-blip Timeout) pins `fetch` at the first
//! failure with no recovery — the exact gap SEC-6 closes with a bounded,
//! transient-only, idempotent-only auto-retry (2 extra attempts = 3 total,
//! ~200/400 ms backoff + seeded jitter, honoring `Retry-After`).
//!
//! ── Why RED today (behavioral, NOT a compile gap) ────────────────────────────
//! Every symbol used here already exists on this tree (`install_http_client`,
//! `fetch_blocking`, `Request`, `Response`, `HttpClient`), so the file COMPILES
//! and fails at the genuine downstream assertion, not at setup:
//!   * A URL-dispatching `HttpClient` is installed into this binary's fresh
//!     first-install-wins slot and logs a per-URL execute count into a
//!     `Mutex<HashMap<String, usize>>` — the closure fills it on EVERY `execute`,
//!     so the count is a REAL work log of production loop iterations, never a
//!     return-value / trace / source-string proxy (AP#15 band-aid-immune).
//!   * `/transient` returns `503` + `Retry-After: 0` for its first two executes
//!     then `200`. Today `fetch_blocking` executes it EXACTLY ONCE, so the log
//!     reads `1` and the recovered status is `503` → the `== 3` / `== 200`
//!     assertions fail. You cannot fake `count == 3` without three real
//!     `execute` calls, nor `status == 200` without the third call landing.
//!   * `Retry-After: 0` means zero backoff, so the greened loop is fast and
//!     deterministic — no wall-clock dependence, no real sleeps to flake on.
//!
//! ── Scope guards (GREEN now AND after — the conservatism controls) ───────────
//!   * `/notfound` (a `404`, GET) must execute EXACTLY ONCE: a 4xx is not
//!     transient → never retried. Green today (single execute) and after the fix.
//!   * `/post` (a `503`, POST) must execute EXACTLY ONCE: POST is not idempotent
//!     → never retried even on a 5xx. Green today and after the fix.
//! These force SEC-6 to be a DISCRIMINATING retry (transient ∧ idempotent), not a
//! blanket "retry everything" that would trivially green the transient arm while
//! flipping these two RED (a retry-all mutation drives both counts to 3).
//!
//! ── Greens on (SEC-6 GAP A wiring) ───────────────────────────────────────────
//! Add `pub struct RetryPolicy` (crates/openapp-net/src/retry.rs; `default()` =
//! 2 extra attempts / 200,400 ms base + seeded jitter / transient-only /
//! idempotent-only / honor `Retry-After`), a `Request::retry(RetryPolicy)`
//! builder + `retry_policy() -> &RetryPolicy` accessor (mirroring the
//! timeout/timeout_value split) + a default field in `Request::new`, and put
//! a crate-internal `run_with_retry(client, request)` LOOP in `fetch_blocking`'s
//! http/https arm ABOVE the `HttpClient` seam: `for attempt in 0..=extra`, call
//! `client.execute`, retry iff `method ∈ {Get, Head}` AND (`Err ∈ {Connect,
//! Timeout}` OR `Ok`-with-5xx) AND budget remains, sleeping `backoff_delay`
//! (a `Retry-After` delta-seconds overrides the computed value; total bounded by
//! `Request::timeout`) via `std::thread::sleep` ON THE WORKER; else return the
//! last outcome. Because the loop sits ABOVE the trait, the installed
//! `HttpClient` seam here reaches it hermetically and its execute-count is the
//! band-aid-immune observable. (No new `NetError` variant — the final outcome is
//! the last attempt's.) The URL image loader auto-benefits: url_image_loader.rs
//! already calls `fetch_blocking` on the worker.
//!
//! ── AP#18 revert-replay ──────────────────────────────────────────────────────
//! After SEC-6 lands, reverting `run_with_retry` back to the single
//! `client.execute` (lib.rs:130-132) re-REDs this test: the transient GET
//! executes==1 with status==503. The `/notfound` and `/post` scope guards stay
//! GREEN across the revert — they are the discrimination controls, not the gap.
//!
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken or invert the
//! assertions (the execute-count log + the recovered status are the load-bearing
//! observables). Its RED status IS the executable acceptance gate for SEC-6 —
//! flip it GREEN only by landing the production wiring above, never by editing
//! the test. See docs/build/WORKFLOW_PLANNING_GUIDE.md, "RED tests are the point".
//!
//! Registry: docs/build/phase7.4-security/INDEX.md
//! ($WORKTREE/docs/build/phase7.4-security/INDEX.md)
//!
//! Hermetic: an injected `HttpClient` fake only — no `TcpListener`, no `ureq`, no
//! external net. Not gated on the `ureq` feature: an installed client wins the
//! process slot before the lazy ureq default is ever consulted (client.rs:58-73),
//! and the retry loop is planned ABOVE the seam, so it greens feature-independently.
//! ONE `#[test]` fn by design: `install_http_client` is a process-global,
//! first-install-wins `OnceLock`, so a second install would silently no-op — a
//! single install per test binary keeps the URL-dispatch client authoritative.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openapp_net::{fetch_blocking, HttpClient, NetError, Request, Response};

/// A URL-dispatching fake transport. On every `execute` it increments a per-URL
/// counter in `counts` (the real work log SEC-6's retry loop drives) and returns
/// a canned outcome keyed on the URL path:
///   * `…/transient` → `503 + Retry-After: 0` for the first two executes, then
///     `200` (a transient failure that recovers within the bounded budget),
///   * `…/notfound`  → `404` (non-transient — must not be retried),
///   * `…/post`      → `503 + Retry-After: 0` (5xx, but reached via a POST —
///     non-idempotent, must not be retried).
struct UrlDispatchClient {
    /// Per-URL execute log — the band-aid-immune observable. Filled inside the
    /// closure on EVERY call, so it counts real production `execute` iterations,
    /// never a return-value proxy.
    counts: Arc<Mutex<HashMap<String, usize>>>,
}

impl HttpClient for UrlDispatchClient {
    fn execute(&self, request: &Request) -> Result<Response, NetError> {
        let url = request.url().to_string();
        // Record this execute FIRST, and capture this URL's 1-based call index.
        let call_index = {
            let mut log = self.counts.lock().expect("counts mutex poisoned");
            let n = log.entry(url.clone()).or_insert(0);
            *n += 1;
            *n
        };

        if url.ends_with("/transient") {
            // Transient 5xx for the first two attempts, then recover to 200 on
            // the third — inside a default 2-extra-attempt (3-total) budget.
            if call_index <= 2 {
                Ok(Response::new(
                    503,
                    vec![("Retry-After".to_string(), "0".to_string())],
                    b"transient-503".to_vec(),
                ))
            } else {
                Ok(Response::new(200, Vec::new(), b"recovered".to_vec()))
            }
        } else if url.ends_with("/notfound") {
            Ok(Response::new(404, Vec::new(), b"not-found".to_vec()))
        } else if url.ends_with("/post") {
            Ok(Response::new(
                503,
                vec![("Retry-After".to_string(), "0".to_string())],
                b"post-503".to_vec(),
            ))
        } else {
            panic!("UrlDispatchClient: unexpected url `{url}`");
        }
    }
}

/// SEC-6 GAP A — a transient 5xx on an idempotent GET is bounded-retried to
/// recovery, while a 4xx (non-transient) and a POST (non-idempotent) are not
/// retried at all. Drives the REAL `fetch_blocking` http arm; asserts the
/// per-URL execute log (band-aid-immune) + the recovered status.
#[test]
fn transient_5xx_get_is_bounded_retried_while_4xx_and_post_are_not() {
    let counts: Arc<Mutex<HashMap<String, usize>>> = Arc::new(Mutex::new(HashMap::new()));
    let _ = openapp_net::install_http_client(Arc::new(UrlDispatchClient {
        counts: Arc::clone(&counts),
    }));

    let base = "http://retry.invalid";

    // Drive all three transfers through the shipped `fetch_blocking` http arm.
    // A 5xx / 4xx exchange still resolves `Ok(Response)` (status is app logic,
    // not a transport failure), so `.expect` only trips on a genuine transport
    // error — never on the status codes themselves.
    let transient = fetch_blocking(&Request::get(format!("{base}/transient")))
        .expect("a completed 5xx exchange is still Ok transport-wise");
    let notfound = fetch_blocking(&Request::get(format!("{base}/notfound")))
        .expect("a completed 404 exchange is Ok");
    let post = fetch_blocking(&Request::post(format!("{base}/post")))
        .expect("a completed 503 POST exchange is Ok");

    let log = counts.lock().expect("counts mutex poisoned");
    let transient_n = log.get(&format!("{base}/transient")).copied().unwrap_or(0);
    let notfound_n = log.get(&format!("{base}/notfound")).copied().unwrap_or(0);
    let post_n = log.get(&format!("{base}/post")).copied().unwrap_or(0);

    // ── GAP A core (RED now: transient_n == 1, transient.status() == 503) ──────
    assert_eq!(
        transient_n, 3,
        "transient GET must execute 3x (1 initial + 2 bounded retries); RED now = 1 — \
         fetch_blocking does a single execute with no retry loop (gap lib.rs:130-132)"
    );
    assert_eq!(
        transient.status(),
        200,
        "transient GET must recover to 200 after the bounded retries; RED now = 503 — \
         the fetch is pinned at the first transient failure"
    );

    // ── Scope guards (GREEN now AND after — the conservatism controls) ─────────
    assert_eq!(
        notfound_n, 1,
        "a 404 is non-transient: it must NEVER be retried (exactly one execute)"
    );
    assert_eq!(notfound.status(), 404, "the 404 status is preserved");
    assert_eq!(
        post_n, 1,
        "a POST is non-idempotent: it must NEVER be retried even on a 5xx (exactly one execute)"
    );
    assert_eq!(
        post.status(),
        503,
        "the POST 503 status is preserved (no retry, no recovery)"
    );
}
