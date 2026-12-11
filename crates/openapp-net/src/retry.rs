//! Bounded, conservative transient-retry policy (phase7.4-security, SEC-6 GAP A).
//!
//! A transient failure (a 503, a wifi-blip [`Timeout`](crate::NetError::Timeout),
//! a refused [`Connect`](crate::NetError::Connect)) should not pin a transfer at
//! its first failure. [`RetryPolicy`] is the BINDING conservative recovery: retry
//! ONLY transient failures, ONLY on idempotent methods (GET/HEAD), a small bounded
//! number of extra attempts, with a short seeded backoff (honoring `Retry-After`).
//!
//! The policy is plain owned data carried on [`Request`](crate::Request) (an
//! additive builder field, no reactive callback); the loop that consults it lives
//! in [`fetch_blocking`](crate::fetch_blocking)'s `http`/`https` arm, above the
//! [`HttpClient`](crate::HttpClient) seam. The backoff is a deterministic pure
//! function of `(attempt, policy, seed)` — no `rand`, no clock — so it is hermetic
//! and wall-clock-free under `Retry-After: 0`.

use std::time::{Duration, SystemTime};

use crate::error::NetError;
use crate::request::Method;
use crate::response::Response;

/// The base backoff schedule (BINDING owner ruling): ~200 ms for the first
/// retry, ~400 ms for the second, doubling, with seeded jitter STRICTLY less than
/// the base at each step (so the windows are disjoint and non-decreasing).
const BACKOFF_BASE_MS: u64 = 200;

/// A bounded, conservative retry policy.
///
/// Retry ONLY transient failures (`Connect`/`Timeout`/5xx), ONLY on idempotent
/// methods (GET/HEAD), up to `max_extra_attempts` extra tries beyond the first
/// (`0` = never retry), with an exponential backoff whose first step is
/// `backoff_base` (200 ms by default). The BINDING [`Default`] is 2 extra attempts
/// (3 transfers total), idempotent-only, transient-only, 200 ms base. Opt out with
/// [`RetryPolicy::none`] via [`Request::retry`](crate::Request::retry); opt a
/// non-idempotent method IN with [`RetryPolicy::allow_non_idempotent`]; retune the
/// schedule with [`RetryPolicy::backoff_base`].
///
/// `Copy` owned data — it clones with the [`Request`](crate::Request) that carries
/// it across to a worker thread with the transfer.
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    max_extra_attempts: u32,
    idempotent_only: bool,
    transient_only: bool,
    backoff_base: Duration,
}

impl Default for RetryPolicy {
    /// The conservative default: 2 extra attempts (3 total), idempotent-only
    /// (GET/HEAD), transient-only (Connect/Timeout/5xx), 200 ms backoff base.
    fn default() -> Self {
        RetryPolicy {
            max_extra_attempts: 2,
            idempotent_only: true,
            transient_only: true,
            backoff_base: Duration::from_millis(BACKOFF_BASE_MS),
        }
    }
}

impl RetryPolicy {
    /// Opt fully out — `0` extra attempts (one execute, never retried).
    pub fn none() -> Self {
        RetryPolicy {
            max_extra_attempts: 0,
            ..RetryPolicy::default()
        }
    }

    /// Exactly `n` extra attempts; the conservative flags are preserved
    /// (idempotent-only and transient-only stay `true`).
    pub fn bounded(n: u32) -> Self {
        RetryPolicy {
            max_extra_attempts: n,
            ..RetryPolicy::default()
        }
    }

    /// Opt this policy IN to retrying NON-idempotent methods (POST/PUT/PATCH/…).
    ///
    /// # Hazard — a retried non-idempotent request can DOUBLE-APPLY
    ///
    /// The BINDING conservative default retries idempotent methods (GET/HEAD)
    /// ONLY, because a retry of a non-idempotent request is not free: when the
    /// failure is network-INDETERMINATE (a [`Timeout`](crate::NetError::Timeout)
    /// can fire on a request the server ALREADY EXECUTED, or on the response path),
    /// the retry re-applies a side effect that already happened. Calling this makes
    /// the caller OWN that risk — mitigate it with an idempotency key, server-side
    /// dedup, or an accepted acceptance of the double-apply.
    ///
    /// The transient-only classification is UNCHANGED: only `Connect`/`Timeout`/5xx
    /// are retried (an Anthropic-style `529` already falls in the 5xx transient
    /// class), and the `max_extra_attempts` budget still bounds the retries.
    pub fn allow_non_idempotent(mut self) -> Self {
        self.idempotent_only = false;
        self
    }

    /// Set the exponential backoff base (the attempt-0 step; default 200 ms).
    ///
    /// The schedule becomes `base << attempt` with seeded jitter STRICTLY `< base`
    /// at each step, so the windows stay disjoint and non-decreasing for any base
    /// `≥ 1 ms`. A sub-millisecond base (including [`Duration::ZERO`]) is CLAMPED to
    /// 1 ms at the backoff-computation site, so a zero base can never divide-by-zero
    /// the jitter mix. A present `Retry-After` still REPLACES the computed backoff.
    pub fn backoff_base(mut self, base: Duration) -> Self {
        self.backoff_base = base;
        self
    }

    /// Extra attempts beyond the first (2 by default; 3 total transfers).
    pub fn max_extra_attempts(&self) -> u32 {
        self.max_extra_attempts
    }

    /// The exponential backoff base (the attempt-0 step; 200 ms by default). The
    /// `_value` suffix disambiguates from the [`backoff_base`](Self::backoff_base)
    /// builder (the builder/accessor-clash convention).
    pub fn backoff_base_value(&self) -> Duration {
        self.backoff_base
    }

    /// Whether retries are restricted to idempotent methods (GET/HEAD) only.
    pub fn idempotent_only(&self) -> bool {
        self.idempotent_only
    }

    /// Whether retries are restricted to transient failures (Connect/Timeout/5xx)
    /// only.
    pub fn transient_only(&self) -> bool {
        self.transient_only
    }

    /// The classification the retry loop consults. Pure: no I/O, no clock.
    ///
    /// `true` iff this `outcome` is retriable under `method` given the flags: an
    /// idempotent method (when `idempotent_only`) AND a transient failure (when
    /// `transient_only`), where transient = a `Connect`/`Timeout` transport error
    /// or a completed exchange with a 5xx status.
    pub(crate) fn should_retry(
        &self,
        method: Method,
        outcome: &Result<Response, NetError>,
    ) -> bool {
        if self.idempotent_only && !matches!(method, Method::Get | Method::Head) {
            return false;
        }
        let transient = match outcome {
            Err(NetError::Connect { .. }) | Err(NetError::Timeout) => true,
            Ok(resp) => (500..600).contains(&resp.status()),
            _ => false,
        };
        !self.transient_only || transient
    }
}

/// The computed backoff for `attempt` (0-based).
///
/// The exponential base (`policy.backoff_base() << attempt`) plus deterministic
/// seeded jitter STRICTLY less than that base. PURE — identical
/// `(attempt, policy, seed)` yield an identical [`Duration`] (no `rand`, no clock).
/// With the DEFAULT 200 ms base: attempt 0 ∈ [200 ms, 400 ms); attempt 1 ∈
/// [400 ms, 800 ms). For a custom `base`: attempt 0 ∈ [base, 2·base); attempt 1 ∈
/// [2·base, 4·base). A sub-millisecond base is clamped to 1 ms. The disjoint
/// windows make the schedule non-decreasing for ANY seed.
///
/// Crate-internal (`pub(crate)`): the retry loop consults it. It is re-exposed as
/// `pub` ONLY under `test`/`__test-support` for the shape witness — it is not
/// stable public API.
#[cfg(not(any(test, feature = "__test-support")))]
pub(crate) fn backoff_delay(attempt: u32, policy: &RetryPolicy, seed: u64) -> Duration {
    backoff_delay_impl(attempt, policy, seed)
}

/// `test`/`__test-support` re-exposure of [`backoff_delay`] for the shape witness.
#[cfg(any(test, feature = "__test-support"))]
pub fn backoff_delay(attempt: u32, policy: &RetryPolicy, seed: u64) -> Duration {
    backoff_delay_impl(attempt, policy, seed)
}

fn backoff_delay_impl(attempt: u32, policy: &RetryPolicy, seed: u64) -> Duration {
    // The per-policy base, in ms. EXPLICIT clamp: a sub-millisecond (incl.
    // `Duration::ZERO`) base becomes 1 ms so the jitter modulus below can never
    // divide by zero and every backoff stays strictly positive. A base too large
    // for `u64` ms saturates rather than wrapping.
    let base_unit_ms = u64::try_from(policy.backoff_base.as_millis())
        .unwrap_or(u64::MAX)
        .max(1);
    let base_ms = base_unit_ms.saturating_mul(1u64 << attempt.min(16));
    // splitmix64-style deterministic mix of (seed, attempt) — NO rand.
    let mut x = seed.wrapping_add((attempt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    let jitter_ms = x % base_ms.max(1); // [0, base) — strictly < base
    Duration::from_millis(base_ms.saturating_add(jitter_ms))
}

/// The delay to actually sleep before `attempt`'s retry.
///
/// A present `Retry-After` REPLACES (does not add to) the computed backoff;
/// absent → the computed [`backoff_delay`] value. Crate-internal, re-exposed as
/// `pub` ONLY under `test`/`__test-support` (see [`backoff_delay`]).
#[cfg(not(any(test, feature = "__test-support")))]
pub(crate) fn effective_backoff(
    attempt: u32,
    policy: &RetryPolicy,
    seed: u64,
    retry_after: Option<Duration>,
) -> Duration {
    effective_backoff_impl(attempt, policy, seed, retry_after)
}

/// `test`/`__test-support` re-exposure of [`effective_backoff`] for the shape witness.
#[cfg(any(test, feature = "__test-support"))]
pub fn effective_backoff(
    attempt: u32,
    policy: &RetryPolicy,
    seed: u64,
    retry_after: Option<Duration>,
) -> Duration {
    effective_backoff_impl(attempt, policy, seed, retry_after)
}

fn effective_backoff_impl(
    attempt: u32,
    policy: &RetryPolicy,
    seed: u64,
    retry_after: Option<Duration>,
) -> Duration {
    match retry_after {
        Some(d) => d,
        // Through the visibility wrapper (not `_impl`) so `backoff_delay` is a
        // live symbol in every build — no dead-code warning, doc-links resolve.
        None => backoff_delay(attempt, policy, seed),
    }
}

/// Parse a `Retry-After` header value into a backoff delay, relative to `now`.
///
/// RFC 9110 §10.2.3 allows TWO forms; this honors both:
///   * delta-seconds (all-ASCII-digits, e.g. `120`) → that many seconds;
///   * an HTTP-date in the IMF-fixdate form (e.g. `Wed, 21 Oct 2026 07:28:00
///     GMT`) → `max(0, date - now)` (an already-elapsed date yields
///     [`Duration::ZERO`], never a negative wait).
///
/// Absent, blank, or otherwise unparseable → `None`, so the caller falls back to
/// the computed [`backoff_delay`]. The obsolete RFC 850 / asctime date forms are
/// not accepted (`Retry-After` uses IMF-fixdate in practice); they degrade to the
/// computed backoff. An over-large delay is bounded at the call site by the
/// loop-entry deadline (the retry loop returns rather than sleeping past it).
///
/// Crate-internal, re-exposed as `pub` ONLY under `test`/`__test-support` (see
/// [`backoff_delay`]) so the shape witness can drive it hermetically with a fixed
/// `now`.
#[cfg(not(any(test, feature = "__test-support")))]
pub(crate) fn parse_retry_after(value: Option<&str>, now: SystemTime) -> Option<Duration> {
    parse_retry_after_impl(value, now)
}

/// `test`/`__test-support` re-exposure of [`parse_retry_after`] for the shape witness.
#[cfg(any(test, feature = "__test-support"))]
pub fn parse_retry_after(value: Option<&str>, now: SystemTime) -> Option<Duration> {
    parse_retry_after_impl(value, now)
}

fn parse_retry_after_impl(value: Option<&str>, now: SystemTime) -> Option<Duration> {
    let v = value?.trim();
    if v.is_empty() {
        return None;
    }
    // delta-seconds form: all ASCII digits.
    if v.bytes().all(|b| b.is_ascii_digit()) {
        return v.parse::<u64>().ok().map(Duration::from_secs);
    }
    // HTTP-date (IMF-fixdate) form: delay = max(0, date - now).
    let target = parse_http_date_unix(v)?;
    let target = if target >= 0 {
        SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(target as u64))?
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(Duration::from_secs(target.unsigned_abs()))?
    };
    Some(target.duration_since(now).unwrap_or(Duration::ZERO))
}

/// Parse the fixed HTTP wire grammar before using the shared civil calendar.
/// RFC 9110 requires a four-digit year at least 1601. The weekday token must
/// be a day-name; its agreement with the date is not used to compute the delay.
fn parse_http_date_unix(value: &str) -> Option<i64> {
    if value.len() != 29 || !value.is_ascii() {
        return None;
    }
    if !matches!(
        &value[..4],
        "Mon," | "Tue," | "Wed," | "Thu," | "Fri," | "Sat," | "Sun,"
    ) || &value[4..5] != " "
        || &value[7..8] != " "
        || &value[11..12] != " "
        || &value[16..17] != " "
        || &value[19..20] != ":"
        || &value[22..23] != ":"
        || &value[25..] != " GMT"
    {
        return None;
    }
    let number = |text: &str| -> Option<u32> {
        text.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| text.parse().ok())
            .flatten()
    };
    let day = number(&value[5..7])? as u8;
    let month = month_num(&value[8..11])? as u8;
    let year = number(&value[12..16])? as i32;
    let hour = number(&value[17..19])? as u8;
    let minute = number(&value[20..22])? as u8;
    let second = number(&value[23..25])? as u8;
    let date = openapp_civil::CalendarDate { year, month, day };
    if year < 1601
        || day == 0
        || day > date.days_in_month()
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    // HTTP permits second 60 for a leap second. The civil family uses POSIX
    // seconds; represent it as the second immediately after :59.
    Some(
        openapp_civil::DateTime::new(
            date,
            openapp_civil::Time::from_hms(hour, minute, second.min(59)),
        )
        .to_unix_seconds()
            + i64::from(second == 60),
    )
}

/// Three-letter English month → `1..=12`.
fn month_num(mon: &str) -> Option<u32> {
    Some(match mon {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    })
}

#[cfg(test)]
mod audit_regressions {
    use super::*;

    #[test]
    fn malformed_http_dates_are_rejected() {
        for date in [
            "Wed, 21 Oct 9223372036854775807 07:28:00 GMT",
            "Wed, 31 Apr 2026 07:28:00 GMT",
            "Wed, 29 Feb 2025 07:28:00 GMT",
            "Wed, 21 Oct 2026 -1:28:00 GMT",
            "Wed, 21 Oct 2026 07:-1:00 GMT",
            "Wed, 21 Oct 2026 07:28:-1 GMT",
            "Nonsense, 21 Oct 2026 07:28:00 GMT",
            "Wed, 1 Oct 2026 07:28:00 GMT",
            "Wed, 21 Oct 026 07:28:00 GMT",
            "Wed, 21 Oct 1600 07:28:00 GMT",
            "Wed, 21 Oct 2026 24:00:00 GMT",
            "Wed, 21 Oct 2026 07:60:00 GMT",
            "Wed, 21 Oct 2026 07:28:61 GMT",
        ] {
            assert_eq!(
                parse_retry_after(Some(date), SystemTime::UNIX_EPOCH),
                None,
                "{date}"
            );
        }
    }

    #[test]
    fn validated_dates_retain_leap_day_leap_second_and_epoch_behavior() {
        assert_eq!(
            parse_http_date_unix("Thu, 01 Jan 1970 00:00:00 GMT"),
            Some(0)
        );
        assert_eq!(
            parse_http_date_unix("Wed, 31 Dec 1969 23:59:60 GMT"),
            Some(0)
        );
        let leap_day = parse_http_date_unix("Thu, 29 Feb 2024 00:00:00 GMT").unwrap();
        let next_day = parse_http_date_unix("Fri, 01 Mar 2024 00:00:00 GMT").unwrap();
        assert_eq!(next_day - leap_day, 86_400);
        assert_eq!(
            parse_retry_after(
                Some("Thu, 01 Jan 1970 00:00:00 GMT"),
                SystemTime::UNIX_EPOCH - Duration::from_secs(1)
            ),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            parse_retry_after(
                Some("Fri, 01 Jan 1601 00:00:00 GMT"),
                SystemTime::UNIX_EPOCH
            ),
            Some(Duration::ZERO)
        );
    }
}
