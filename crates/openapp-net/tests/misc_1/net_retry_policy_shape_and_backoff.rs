//! INTENTIONAL RED (greenfield compile-gap → assertion-RED) — phase7.4-security,
//! entry SEC-6, GAP A: the `RetryPolicy` public shape + the pure seeded
//! `backoff_delay` / `effective_backoff` helpers + the explicit-policy opt-out
//! and non-idempotent-POST conservatism controls.
//!
//! EXPECTED TO FAIL until phase7.4-security SEC-6 lands `pub struct RetryPolicy`
//! + `Request::retry` / `Request::retry_policy` + the pure backoff helpers (and
//! the `run_with_retry` loop the behavioral halves consult).
//!
//! ── Division of labour (do NOT fold these into one file) ─────────────────────
//! This is the SHAPE + PURE-BACKOFF half of SEC-6 GAP A. Its sibling
//! `crates/openapp-net/tests/net_retry_transient_bounded.rs` is the BEHAVIORAL
//! half: it drives the DEFAULT policy through `fetch_blocking` and pins the
//! positive "retries actually fire" observable (a transient `503` GET recovers to
//! `200` in EXACTLY 3 executes) plus the default-policy scope guards. That sibling
//! compiles today (it names no new symbol) and is assertion-RED. THIS file names
//! the new SEC-6 API directly, so it is compile-gap RED today and becomes
//! assertion-RED the moment a bare type-stub lands (see "Why RED" below). The two
//! are complementary — the sibling forces the loop to exist; this file forces the
//! loop to CONSULT the per-`Request` policy (opt-out honored, POST never retried)
//! and forces the backoff to be a deterministic, bounded, SEEDED pure function.
//!
//! ── Gap (file:line — re-derived on this tree, worktree phase7.4-plan) ─────────
//!   * crates/openapp-net/src/request.rs — `Request` carries NO retry field
//!     (struct fields 72-81), NO `retry(...)` builder (builders end at
//!     `user_agent` 142-145), NO `retry_policy()` accessor (accessors end at
//!     `user_agent_str` 183-185), and `Request::new` inits none (96-107).
//!   * crates/openapp-net/src/lib.rs:47-53 — the module set has NO `mod retry;`;
//!     lib.rs:55-60 — the `pub use` block has NO `pub use retry::{RetryPolicy,
//!     backoff_delay, effective_backoff};`. So `openapp_net::RetryPolicy` /
//!     `backoff_delay` / `effective_backoff` do not resolve.
//!   * crates/openapp-net/src/lib.rs:130-132 — the http/https arm is a SINGLE
//!     `client::resolve_client().ok_or(NetError::NoClient)?.execute(request)`;
//!     crates/openapp-net/src/ureq_client.rs:155-157 — one `agent.run`. No loop
//!     anywhere consults a policy.
//!   * `grep -riE 'RetryPolicy|retry|backoff|Retry-After' crates/openapp-net/src`
//!     = NONE (verified). The whole SEC-6 surface is absent.
//!
//! ── Band-aid-immune observables ──────────────────────────────────────────────
//!   * (a) SHAPE — real values read off the BUILT `Request` / constructed policy:
//!     `Request::get(url).retry_policy().max_extra_attempts() == 2`, plus
//!     `.idempotent_only()` / `.transient_only()` both `true` (the BINDING
//!     conservative default), and `RetryPolicy::none().max_extra_attempts() == 0`
//!     via `Request::retry(RetryPolicy::none())`. Not a proxy — the `u32`/`bool`
//!     the accessor returns.
//!   * (b) OPT-OUT + POST controls — a real execute counter (`AtomicUsize` filled
//!     INSIDE `HttpClient::execute`, an always-`503`+`Retry-After: 0` fake) read
//!     across the shipped `fetch_blocking` http arm:
//!       – `Request::get(url).retry(RetryPolicy::none())` executes EXACTLY ONCE
//!         (count delta == 1): the per-`Request` opt-out is CONSULTED, so even a
//!         normally-retriable GET+503 is not retried. A greened loop that ignored
//!         the policy (always the default 2 extra) would drive this to 3 → RED.
//!       – `Request::post(url).retry(RetryPolicy::bounded(2))` executes EXACTLY
//!         ONCE (count delta == 1): a POST is non-idempotent, so even an EXPLICIT
//!         budget of 2 does not force a retry. A budget-only loop (ignoring the
//!         method) would drive this to 3 → RED. (The positive count==3 case lives
//!         in the sibling, so this file's controls are meaningful against the loop
//!         the sibling forces to exist.)
//!   * (c) PURE BACKOFF — the real `Duration` the production helpers return:
//!     determinism across repeats (no `rand`), the exponential non-decreasing
//!     200/400 ms base with jitter STRICTLY < base (the BINDING owner ruling),
//!     seed-derived jitter (varies across seeds — a constant no-jitter delay is
//!     RED), and a `Retry-After` override that REPLACES (not adds to) the computed
//!     value. No trace, no return-value, no source-string proxy anywhere.
//!
//! ── Why RED (compile-gap now, assertion-RED on a bare type stub) ─────────────
//! `RetryPolicy`, `Request::retry`, `Request::retry_policy`, `backoff_delay`, and
//! `effective_backoff` are all absent, so this target fails to COMPILE (E0432 on
//! the `use`, E0599 on the `Request` methods). Per this repo's idiom a compile-gap
//! RED is the correct RED for genuinely-new API when the banner says so and the
//! observable is real once the API lands (WORKFLOW_PLANNING_GUIDE.md — "RED tests
//! are the point"). Scoped to the NAMED target `--test
//! net_retry_policy_shape_and_backoff`, so no other openapp-net binary is
//! disturbed. The moment SEC-6 adds even a bare type-stub (the struct + builders +
//! accessor + a ZERO `backoff_delay`), the file compiles and (c) is assertion-RED:
//! a zero/constant backoff fails the 200/400 ms windows and the seed-variation
//! check; the full backoff + the policy-consulting loop are what green everything.
//! Greenability: every symbol is called DIRECTLY here and the planned mechanism is
//! exactly a plain additive struct + builder/accessor + two pure fns + the
//! `run_with_retry` loop — no structural obstacle.
//!
//! ── AP#18 revert-replay ──────────────────────────────────────────────────────
//! After SEC-6 greens this: (a) flip the `Request::new` retry-field default off
//! `RetryPolicy::default()` (or hard-code the accessor) → the `== 2` /
//! `idempotent_only` / `transient_only` asserts re-RED. (b) make `run_with_retry`
//! ignore `request.retry_policy()` (always the default budget) → the
//! `retry(none())` GET drives to 3 → RED; drop the `method ∈ {Get, Head}` guard →
//! the `retry(bounded(2))` POST drives to 3 → RED. (c) replace the seeded jitter
//! with a constant, drop the exponential doubling, or make `effective_backoff` ADD
//! rather than REPLACE the `Retry-After` value → the corresponding window /
//! determinism / seed-variation / override asserts re-RED. None can be satisfied
//! by a band-aid that lacks the genuine per-`Request` policy + deterministic
//! seeded backoff.
//!
//! ── DO NOT ───────────────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, DO NOT
//! weaken/invert the assertions. Its RED status IS the SEC-6 GAP-A shape+backoff
//! acceptance gate; it flips GREEN only when the production wiring lands, never by
//! editing the test. See docs/build/WORKFLOW_PLANNING_GUIDE.md, "RED tests are the
//! point".
//!
//! Registry: docs/build/phase7.4-security/INDEX.md
//! ($WORKTREE/docs/build/phase7.4-security/INDEX.md)
//!
//! Hermetic: an injected `HttpClient` fake only (no `TcpListener`, no `ureq`, no
//! external net) for (b); pure function calls for (a)/(c). Not gated on the `ureq`
//! feature — an installed client wins the process slot before the lazy ureq
//! default is consulted (client.rs:58-73), and the retry loop is planned ABOVE the
//! seam. The behavioral (b) test installs the process-global, first-install-wins
//! `HttpClient` `OnceLock` ONCE and issues its two `fetch_blocking` calls
//! sequentially in that single `#[test]`; the shape/backoff tests touch no client,
//! so they parallelise safely alongside it.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use openapp_net::{
    backoff_delay, effective_backoff, fetch_blocking, parse_retry_after, HttpClient, NetError,
    Request, Response, RetryPolicy,
};

/// The BINDING owner ruling fixes the exponential base schedule: ~200 ms for the
/// first backoff, ~400 ms for the second (doubling), with jitter STRICTLY less
/// than the base. These windows encode both "base non-decreasing / exponential"
/// (attempt-1 base is double attempt-0) and "jitter < base" (each delay stays
/// under `2 * base`).
const BASE_ATTEMPT_0: Duration = Duration::from_millis(200);
const BASE_ATTEMPT_1: Duration = Duration::from_millis(400);

// ─────────────────────────────────────────────────────────────────────────────
// (a) SHAPE — RetryPolicy constructors + the Request builder/accessor split.
// ─────────────────────────────────────────────────────────────────────────────

/// The default `RetryPolicy` on a freshly-built `Request` is the BINDING
/// conservative default: 2 extra attempts (3 total), idempotent-only,
/// transient-only. `none()` opts fully out (0 extra), `bounded(n)` sets exactly
/// `n`. Read as the real `u32`/`bool` off the built value — no proxy.
#[test]
fn retry_policy_default_and_constructors_shape() {
    // The default carried by `Request::new` — read through the accessor half of
    // the builder/accessor split (mirrors `timeout` → `timeout_value`).
    let req = Request::get("http://x.invalid");
    let default_policy = req.retry_policy();
    assert_eq!(
        default_policy.max_extra_attempts(),
        2,
        "the BINDING default is 2 extra attempts (3 total)"
    );
    assert!(
        default_policy.idempotent_only(),
        "the BINDING default retries idempotent methods ONLY (GET/HEAD)"
    );
    assert!(
        default_policy.transient_only(),
        "the BINDING default retries transient failures ONLY (Connect/Timeout/5xx)"
    );

    // The constructors, read directly (independent of the Request wiring).
    assert_eq!(
        RetryPolicy::default().max_extra_attempts(),
        2,
        "RetryPolicy::default() == 2 extra attempts"
    );
    assert_eq!(
        RetryPolicy::none().max_extra_attempts(),
        0,
        "RetryPolicy::none() opts fully out — 0 extra attempts"
    );
    assert_eq!(
        RetryPolicy::bounded(5).max_extra_attempts(),
        5,
        "RetryPolicy::bounded(n) sets exactly n extra attempts"
    );

    // The `retry(...)` builder threads the chosen policy into the accessor and
    // clobbers none of its neighbours (mirrors the other additive builders).
    let opted_out = Request::get("http://x.invalid")
        .timeout(Duration::from_secs(9))
        .retry(RetryPolicy::none())
        .max_response_bytes(1234);
    assert_eq!(
        opted_out.retry_policy().max_extra_attempts(),
        0,
        "`Request::retry(RetryPolicy::none())` opts this request out of retries"
    );
    assert_eq!(
        opted_out.timeout_value(),
        Some(Duration::from_secs(9)),
        "retry() must not clobber timeout"
    );
    assert_eq!(
        opted_out.max_response_bytes_value(),
        1234,
        "retry() must not clobber max_response_bytes"
    );

    // The policy is owned data that survives Clone (the request crosses to a
    // worker by value with the transfer).
    let cloned = opted_out.clone();
    assert_eq!(
        cloned.retry_policy().max_extra_attempts(),
        0,
        "the retry policy must survive Clone (Request crosses to the worker by value)"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// (b) OPT-OUT + non-idempotent-POST controls — the policy is CONSULTED per call.
// ─────────────────────────────────────────────────────────────────────────────

/// A fake transport that always returns `503 + Retry-After: 0` and counts EVERY
/// `execute` call in a shared `AtomicUsize`. The counter is filled INSIDE
/// `execute`, so it is a real work log of the production loop's iterations — never
/// a return-value / trace / source-string proxy (AP#15 band-aid-immune).
struct Always503 {
    executes: Arc<AtomicUsize>,
}

impl HttpClient for Always503 {
    fn execute(&self, _request: &Request) -> Result<Response, NetError> {
        self.executes.fetch_add(1, Ordering::SeqCst);
        // A completed 5xx exchange is still `Ok(Response)` — status is app logic,
        // not a transport failure. `Retry-After: 0` means a greened loop would use
        // zero backoff, keeping this test fast and wall-clock-free.
        Ok(Response::new(
            503,
            vec![("Retry-After".to_string(), "0".to_string())],
            b"always-503".to_vec(),
        ))
    }
}

/// With an always-`503` transport: an explicit `RetryPolicy::none()` on an
/// otherwise-retriable GET suppresses ALL retries (opt-out consulted), and an
/// explicit `RetryPolicy::bounded(2)` on a POST still triggers NO retry
/// (non-idempotent). Both must execute EXACTLY ONCE. ONE `#[test]` by design: the
/// `HttpClient` slot is a process-global, first-install-wins `OnceLock`, so a
/// single install per binary keeps this fake authoritative for both calls.
#[test]
fn opt_out_and_post_budget_are_not_retried() {
    let executes = Arc::new(AtomicUsize::new(0));
    let _ = openapp_net::install_http_client(Arc::new(Always503 {
        executes: Arc::clone(&executes),
    }));

    // ── Opt-out: RetryPolicy::none() on a GET+503 → exactly one execute. ───────
    let before = executes.load(Ordering::SeqCst);
    let resp =
        fetch_blocking(&Request::get("http://retry.invalid/opt-out").retry(RetryPolicy::none()))
            .expect("a completed 503 exchange is still Ok transport-wise");
    let opt_out_executes = executes.load(Ordering::SeqCst) - before;
    assert_eq!(
        opt_out_executes, 1,
        "RetryPolicy::none() must be CONSULTED — an opted-out GET+503 executes exactly once, \
         not the default 2 extra attempts"
    );
    assert_eq!(
        resp.status(),
        503,
        "with retries opted out the un-retried 503 is returned as-is"
    );

    // ── Non-idempotent: bounded(2) on a POST+503 → still exactly one execute. ──
    let before = executes.load(Ordering::SeqCst);
    let resp =
        fetch_blocking(&Request::post("http://retry.invalid/post").retry(RetryPolicy::bounded(2)))
            .expect("a completed 503 POST exchange is still Ok transport-wise");
    let post_executes = executes.load(Ordering::SeqCst) - before;
    assert_eq!(
        post_executes, 1,
        "a POST is non-idempotent: even an EXPLICIT budget of 2 must NOT force a retry — \
         the method classification is consulted, not just the count"
    );
    assert_eq!(
        resp.status(),
        503,
        "the non-retried POST 503 is returned as-is (no retry, no recovery)"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// (c) PURE BACKOFF — deterministic, exponential, bounded jitter, Retry-After wins.
// ─────────────────────────────────────────────────────────────────────────────

/// `backoff_delay(attempt, &policy, seed)` is a pure function: identical inputs
/// yield identical `Duration`s (no `rand`), the base is exponential /
/// non-decreasing (200 ms → 400 ms), the jitter is seed-derived and STRICTLY less
/// than the base, and `effective_backoff` lets a `Retry-After` REPLACE the
/// computed value.
#[test]
fn backoff_is_deterministic_bounded_and_retry_after_overrides() {
    let policy = RetryPolicy::default();

    // ── Base + bounded jitter (the BINDING 200/400 ms exponential schedule). ───
    let d0 = backoff_delay(0, &policy, 12_345);
    assert!(
        d0 >= BASE_ATTEMPT_0,
        "attempt-0 backoff must include the 200 ms base (got {d0:?})"
    );
    assert!(
        d0 < BASE_ATTEMPT_0 * 2,
        "attempt-0 jitter must be STRICTLY < base — delay stays under 400 ms (got {d0:?})"
    );
    let d1 = backoff_delay(1, &policy, 12_345);
    assert!(
        d1 >= BASE_ATTEMPT_1,
        "attempt-1 base must double to 400 ms (exponential, non-decreasing) (got {d1:?})"
    );
    assert!(
        d1 < BASE_ATTEMPT_1 * 2,
        "attempt-1 jitter must be STRICTLY < base — delay stays under 800 ms (got {d1:?})"
    );
    assert!(
        d1 > d0,
        "base must be non-decreasing across attempts: the 400 ms window sits strictly above \
         the 200 ms window regardless of seed (d0={d0:?}, d1={d1:?})"
    );

    // ── Determinism: repeated identical calls are byte-identical (no rand). ────
    for seed in [0u64, 1, 42, 7, 1_000_003, u64::MAX] {
        let first = backoff_delay(1, &policy, seed);
        for _ in 0..5 {
            assert_eq!(
                backoff_delay(1, &policy, seed),
                first,
                "backoff_delay must be a PURE function of (attempt, policy, seed) — a `rand` \
                 source would make repeats differ (seed={seed})"
            );
        }
    }

    // ── Seeded jitter EXISTS: the delay varies across seeds (a constant,
    //    no-jitter delay across a spread of seeds violates the spec). ───────────
    let mut distinct = HashSet::new();
    for seed in [
        0u64,
        1,
        2,
        7,
        42,
        100,
        9_999,
        1_000_003,
        u64::MAX / 2,
        u64::MAX,
    ] {
        distinct.insert(backoff_delay(0, &policy, seed));
    }
    assert!(
        distinct.len() >= 2,
        "backoff must apply SEEDED jitter — a delay identical across every seed means no jitter \
         (got {} distinct values)",
        distinct.len()
    );

    // ── Retry-After REPLACES (does not add to) the computed backoff. ───────────
    let computed = backoff_delay(0, &policy, 55);
    assert_eq!(
        effective_backoff(0, &policy, 55, None),
        computed,
        "with no Retry-After, effective_backoff is exactly the computed backoff"
    );
    let retry_after = Duration::from_secs(5);
    assert_eq!(
        effective_backoff(0, &policy, 55, Some(retry_after)),
        retry_after,
        "a present Retry-After OVERRIDES (replaces, not adds to) the computed backoff — \
         5 s, not 5 s + ~200 ms"
    );
    assert_eq!(
        effective_backoff(1, &policy, 55, Some(Duration::ZERO)),
        Duration::ZERO,
        "Retry-After: 0 => zero backoff (the fast-path the behavioral witness relies on)"
    );
}

/// `parse_retry_after` honors BOTH RFC 9110 forms: delta-seconds (all-digits) AND
/// an IMF-fixdate HTTP-date (`Wed, 21 Oct 2026 07:28:00 GMT` → `max(0, date -
/// now)`). Fully hermetic — the HTTP-date's absolute time is recovered by parsing
/// it against the epoch, then `now` is driven around it, so no wall clock is read.
#[test]
fn retry_after_parses_delta_seconds_and_http_date() {
    use std::time::{SystemTime, UNIX_EPOCH};

    // ── delta-seconds form (all ASCII digits) → that many seconds. ─────────────
    assert_eq!(
        parse_retry_after(Some("7"), SystemTime::now()),
        Some(Duration::from_secs(7)),
        "a numeric Retry-After is delta-seconds"
    );
    assert_eq!(
        parse_retry_after(Some(" 0 "), SystemTime::now()),
        Some(Duration::ZERO),
        "`Retry-After: 0` → zero (trimmed)"
    );
    // Non-numeric garbage / absent → None (caller falls back to computed backoff).
    assert_eq!(parse_retry_after(Some("soon-ish"), SystemTime::now()), None);
    assert_eq!(parse_retry_after(None, SystemTime::now()), None);

    // ── HTTP-date (IMF-fixdate) form. ─────────────────────────────────────────
    let date = "Wed, 21 Oct 2026 07:28:00 GMT";
    // Parsed against the epoch, the returned delay IS the date's absolute Unix
    // time — a real, specific 2026 timestamp (a stub returning 0/None would fail
    // here, so this is band-aid-immune).
    let abs = parse_retry_after(Some(date), UNIX_EPOCH).expect("a valid HTTP-date must parse");
    assert!(
        abs > Duration::from_secs(1_700_000_000) && abs < Duration::from_secs(2_000_000_000),
        "the HTTP-date must parse to a real ~2026 Unix time, got {abs:?}"
    );
    // now = 120 s BEFORE the date → a bounded positive delay of exactly 120 s.
    let now = UNIX_EPOCH + abs - Duration::from_secs(120);
    assert_eq!(
        parse_retry_after(Some(date), now),
        Some(Duration::from_secs(120)),
        "a near-future HTTP-date yields max(0, date - now)"
    );
    // now = AFTER the date (already elapsed) → 0, never a negative wait.
    let now_after = UNIX_EPOCH + abs + Duration::from_secs(999);
    assert_eq!(
        parse_retry_after(Some(date), now_after),
        Some(Duration::ZERO),
        "an already-elapsed HTTP-date yields a zero delay"
    );

    // A malformed date (bad month) is NOT a date → None (fall back to backoff).
    assert_eq!(
        parse_retry_after(Some("Wed, 21 Zzz 2026 07:28:00 GMT"), UNIX_EPOCH),
        None,
        "a structurally-invalid HTTP-date falls back to the computed backoff"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// (d) K1 — `backoff_base(Duration)`: the exponential schedule is BASE-RELATIVE.
// ─────────────────────────────────────────────────────────────────────────────

/// `RetryPolicy::backoff_base(base)` rescales the whole exponential schedule to
/// `base << attempt` with seeded jitter STRICTLY < the (rescaled) base, the
/// windows stay disjoint + non-decreasing, and `backoff_base_value()` reads the
/// chosen `Duration` back. `Duration::ZERO` is CLAMPED to 1 ms (no panic, no
/// divide-by-zero in the jitter mix). The default (200 ms) is UNCHANGED.
///
/// RED at HEAD: `backoff_base` / `backoff_base_value` do not exist (E0599), and
/// even a bare-stub landing that ignored the field in `backoff_delay` would keep
/// the 50 ms / clamped windows RED. AP#18: reverting `backoff_delay_impl` to the
/// hard-coded 200 ms const re-REDs the 50 ms and ZERO-base windows.
#[test]
fn backoff_base_rescales_schedule_and_clamps_zero() {
    // ── The accessor reads the chosen base back (shape). ──────────────────────
    let base_50 = RetryPolicy::default().backoff_base(Duration::from_millis(50));
    assert_eq!(
        base_50.backoff_base_value(),
        Duration::from_millis(50),
        "backoff_base(50ms) must be readable back via backoff_base_value()"
    );
    // The default is UNCHANGED — 200 ms, the const source of truth.
    assert_eq!(
        RetryPolicy::default().backoff_base_value(),
        Duration::from_millis(200),
        "the BINDING default backoff base is 200 ms (unchanged)"
    );
    // The builder does not disturb the other conservative flags.
    assert_eq!(base_50.max_extra_attempts(), 2);
    assert!(base_50.idempotent_only());
    assert!(base_50.transient_only());

    // ── 50 ms base → attempt 0 ∈ [50, 100), attempt 1 ∈ [100, 200), all seeds. ─
    for seed in [0u64, 1, 42, 7, 9_999, 1_000_003, u64::MAX / 3, u64::MAX] {
        let d0 = backoff_delay(0, &base_50, seed);
        assert!(
            d0 >= Duration::from_millis(50) && d0 < Duration::from_millis(100),
            "attempt-0 with a 50 ms base must land in [50, 100) ms (seed={seed}, got {d0:?})"
        );
        let d1 = backoff_delay(1, &base_50, seed);
        assert!(
            d1 >= Duration::from_millis(100) && d1 < Duration::from_millis(200),
            "attempt-1 with a 50 ms base must double to [100, 200) ms (seed={seed}, got {d1:?})"
        );
        assert!(
            d1 > d0,
            "the rescaled windows stay disjoint + non-decreasing (seed={seed}, d0={d0:?}, d1={d1:?})"
        );
    }

    // ── Determinism carries under a custom base (still no rand). ──────────────
    let first = backoff_delay(1, &base_50, 12_345);
    for _ in 0..5 {
        assert_eq!(
            backoff_delay(1, &base_50, 12_345),
            first,
            "backoff_delay stays a PURE function of (attempt, policy, seed) under a custom base"
        );
    }

    // ── Duration::ZERO base → CLAMPED to 1 ms, no panic, window from 1 ms. ─────
    let base_zero = RetryPolicy::default().backoff_base(Duration::ZERO);
    for seed in [0u64, 1, 42, u64::MAX] {
        let d0 = backoff_delay(0, &base_zero, seed);
        assert!(
            d0 >= Duration::from_millis(1) && d0 < Duration::from_millis(2),
            "a ZERO base must clamp to 1 ms — attempt-0 in [1, 2) ms, never a panic/divide-by-zero \
             (seed={seed}, got {d0:?})"
        );
    }

    // ── The default policy's windows are byte-identical to the pre-K1 schedule. ─
    let def = RetryPolicy::default();
    let e0 = backoff_delay(0, &def, 55);
    let e1 = backoff_delay(1, &def, 55);
    assert!(
        e0 >= BASE_ATTEMPT_0 && e0 < BASE_ATTEMPT_0 * 2,
        "default attempt-0 window unchanged: [200, 400) ms (got {e0:?})"
    );
    assert!(
        e1 >= BASE_ATTEMPT_1 && e1 < BASE_ATTEMPT_1 * 2,
        "default attempt-1 window unchanged: [400, 800) ms (got {e1:?})"
    );
}
