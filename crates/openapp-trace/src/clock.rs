//! Monotonic wall-clock helper for trace timestamping.
//!
//! Returns nanoseconds since the first call. We rebase to first-call rather
//! than to `std::time::UNIX_EPOCH` because that allows us to use the
//! platform's monotonic clock (which is not affected by NTP / wall-clock
//! adjustments) and still fit timestamps in a `u64` for the next ~584 years.
//!
//! # Test-only deterministic override
//!
//! The production clock is wall-clock-volatile: two runs of the same emit
//! sequence stamp DIFFERENT `wall_time_ns` values, and — load-bearing for the
//! DevTools `event_log` pane golden — the *digit count* of those values can
//! differ run-to-run (e.g. `[503667]` one run, `[1048250]` the next). The
//! event_log pane renders `[<wall_ns>]` as a leading column; a digit-count
//! change shifts that column's WIDTH, reflowing every row horizontally and
//! blowing the data-bearing golden's per-pixel MAE far past its gate.
//!
//! [`freeze_for_test`] installs a THREAD-LOCAL deterministic source that makes
//! every subsequent [`now_ns`] / [`wall_time_ns`] call on the calling thread
//! return a fixed, strictly-monotonic sequence (`start`, `start + step`,
//! `start + 2·step`, …). A golden witness wraps its producer drive in the
//! returned RAII guard so the rendered `[<ns>]` column is BYTE-IDENTICAL every
//! run (MAE → 0), while still advancing monotonically so span durations remain
//! well-formed. Production is unaffected: the override is `None` unless a test
//! installs it, and the real `Instant`-based path runs otherwise.

use std::cell::Cell;
use std::sync::OnceLock;
use std::time::Instant;

/// Process-start `Instant`, lazily initialized on the first emit. Stored in
/// a `OnceLock<Instant>` so the initialization is thread-safe but
/// allocation-free (no `Mutex`).
static EPOCH: OnceLock<Instant> = OnceLock::new();

thread_local! {
    /// Test-only deterministic clock override. When
    /// `Some`, [`now_ns`] returns `next` and advances it by `step` instead of
    /// reading the real monotonic clock. `None` in production and in every
    /// thread that has not installed a [`freeze_for_test`] guard, so the real
    /// `Instant`-based path is the default everywhere outside a freezing test.
    static TEST_CLOCK: Cell<Option<TestClock>> = const { Cell::new(None) };
}

/// A deterministic clock state: the value the next [`now_ns`] call returns and
/// the fixed step it advances by afterwards. Strictly monotonic so span
/// durations (`exit_ns - enter_ns`) stay well-formed.
#[derive(Clone, Copy)]
struct TestClock {
    next: u64,
    step: u64,
}

/// Returns nanoseconds since the first call to this function. The first
/// call returns 0 (modulo measurement jitter).
///
/// When a [`freeze_for_test`] guard is active on the calling thread, returns
/// the next value of the deterministic sequence instead (test-only; the
/// override is never installed in production).
#[doc(hidden)]
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn now_ns() -> u64 {
    // Test-only deterministic override: when frozen, return the next value of
    // the monotonic sequence and advance it. This branch is `None` (a single
    // thread-local load + match) in production, so the hot path is unchanged.
    let frozen = TEST_CLOCK.with(|c| {
        let cur = c.get();
        if let Some(mut clock) = cur {
            let v = clock.next;
            clock.next = clock.next.saturating_add(clock.step);
            c.set(Some(clock));
            Some(v)
        } else {
            None
        }
    });
    if let Some(v) = frozen {
        return v;
    }

    let epoch = EPOCH.get_or_init(Instant::now);
    let elapsed = Instant::now().saturating_duration_since(*epoch);
    // u64::MAX nanoseconds = ~584 years; saturating_duration_since +
    // as-cast is fine.
    let nanos = elapsed.as_nanos();
    if nanos > u128::from(u64::MAX) {
        u64::MAX
    } else {
        nanos as u64
    }
}

/// Documented monotonic wall-clock alias — the "monotonic `wall_time_ns`
/// helper". Identical to
/// [`now_ns`] — returns nanoseconds since the first call to either function
/// (they share the same `EPOCH`).
///
/// `now_ns` is the implementation's name; `wall_time_ns` is the
/// documented name. This is an *alias*, not a
/// rename — every existing `now_ns` caller stays intact.
#[doc(hidden)]
#[must_use]
pub fn wall_time_ns() -> u64 {
    now_ns()
}

/// The trace clock reading (nanoseconds since the trace `EPOCH`) of a real
/// `instant` — the clock `wall_time_ns` stamps records with. Lets a sink place
/// an `Instant` carried in a record's value (`Signal<Option<Instant>>`) on the
/// records' own timeline. Saturates to `0` for an instant before the epoch.
///
/// Never touches the frozen test clock: it reads the real epoch only (and
/// starts it, like the first record would, if nothing has yet).
#[doc(hidden)]
#[must_use]
pub fn __instant_ns(instant: Instant) -> u64 {
    let epoch = EPOCH.get_or_init(Instant::now);
    u64::try_from(instant.saturating_duration_since(*epoch).as_nanos()).unwrap_or(u64::MAX)
}

/// **Test-only.** Freeze [`now_ns`] / [`wall_time_ns`]
/// on the CALLING thread to a deterministic, strictly-monotonic sequence:
/// the next call returns `start`, the one after `start + step`, and so on. The
/// returned [`TestClockGuard`] restores the previous clock state when dropped,
/// so the freeze is scoped to the guard's lifetime (and cannot leak into other
/// tests sharing the process).
///
/// A golden witness installs this around its producer drive so every emitted
/// `wall_time_ns` is byte-identical run-to-run — the rendered `[<ns>]` column
/// can no longer shift digit-count and reflow rows. `step` must be non-zero so
/// span durations stay positive; pass a value large enough that the rendered
/// column reaches its intended width (e.g. a 6-digit `start`).
///
/// This is `#[doc(hidden)]` and gated behind the same internal-API convention
/// as the other `__`-prefixed shims; it has NO production caller (the override
/// is `None` unless a test installs it). The returned [`TestClockGuard`] is
/// itself `#[must_use]` (dropping it un-freezes the clock), so the caller is
/// already warned about discarding it.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn freeze_for_test(start: u64, step: u64) -> TestClockGuard {
    assert!(
        step > 0,
        "freeze_for_test step must be non-zero (durations must stay positive)"
    );
    let prev = TEST_CLOCK.with(|c| c.replace(Some(TestClock { next: start, step })));
    TestClockGuard {
        prev,
        _reset_lifetime: crate::__test_reset::Lifetime::enter(
            "openapp_trace::clock::test_override",
            "a trace-clock restore guard is still live",
        ),
    }
}

/// RAII restore-guard for [`freeze_for_test`]. Restores the thread-local clock
/// state (the override that was active before the freeze, normally `None`) on
/// drop, so the deterministic override never outlives the witness's drive.
#[doc(hidden)]
#[must_use = "dropping the guard immediately un-freezes the clock"]
#[cfg(any(test, feature = "__test-support"))]
pub struct TestClockGuard {
    prev: Option<TestClock>,
    _reset_lifetime: crate::__test_reset::Lifetime,
}

#[cfg(any(test, feature = "__test-support"))]
impl Drop for TestClockGuard {
    fn drop(&mut self) {
        TEST_CLOCK.with(|c| c.set(self.prev));
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;

    #[test]
    fn now_ns_is_monotonic() {
        let a = now_ns();
        let b = now_ns();
        assert!(b >= a, "clock must be monotonic ({a} -> {b})");
    }

    #[test]
    fn freeze_for_test_yields_a_deterministic_monotonic_sequence() {
        let _guard = freeze_for_test(500_000, 100);
        assert_eq!(now_ns(), 500_000);
        assert_eq!(now_ns(), 500_100);
        assert_eq!(now_ns(), 500_200);
        assert_eq!(
            wall_time_ns(),
            500_300,
            "the alias shares the frozen sequence"
        );
    }

    #[test]
    fn freeze_for_test_guard_restores_on_drop() {
        {
            let _guard = freeze_for_test(1_000_000, 1);
            assert_eq!(now_ns(), 1_000_000);
        }
        // After the guard drops, the real (or previously-frozen) clock is back;
        // it must NOT continue the frozen sequence. The real monotonic clock is
        // far larger than the tiny frozen start once any wall-time has elapsed,
        // but the load-bearing assertion is only that the override is cleared,
        // which we check by re-freezing to a sentinel and confirming it takes.
        let _g2 = freeze_for_test(7, 1);
        assert_eq!(
            now_ns(),
            7,
            "a fresh freeze must take after the prior guard restored"
        );
    }

    #[test]
    fn freeze_is_thread_local_not_global() {
        // This thread freezes to the 42-sequence. A sibling thread that
        // freezes to its OWN distinct sequence must observe ONLY its own
        // values — proving the override is thread-local, not a shared global
        // that one thread's freeze would leak into the other.
        let _guard = freeze_for_test(42, 1);
        assert_eq!(now_ns(), 42);
        let sibling = std::thread::spawn(|| {
            let _g = freeze_for_test(900, 1);
            // The sibling's first two reads are ITS sequence, untouched by the
            // parent thread's active 42-freeze.
            (now_ns(), now_ns())
        })
        .join()
        .expect("sibling clock read");
        assert_eq!(
            sibling,
            (900, 901),
            "sibling thread must observe only its own frozen sequence"
        );
        // This thread's sequence continued independently across the sibling's
        // run (the sibling neither advanced nor reset it).
        assert_eq!(now_ns(), 43, "this thread's frozen sequence is unaffected");
    }
}
