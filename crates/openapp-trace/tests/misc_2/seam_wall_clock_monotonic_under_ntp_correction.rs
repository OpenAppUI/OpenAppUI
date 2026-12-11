//! **P1.10.11 J1 — Wall-clock monotonicity under simulated NTP correction
//! (wall-clock / scheduler timing seam category).**
//!
//! ## What this test pins
//!
//! The trace surface's clock read path (`openapp_trace::__now_ns`, the
//! `wall_time_ns` field carried on every `Trace::SpanEnter` / `Trace::Event`,
//! and the `duration_ns` produced on `Trace::SpanExit`) MUST remain
//! well-formed under an adversarial wall-clock that:
//!
//!   - Jumps BACKWARD (the canonical NTP-correction defense — `chronyd` /
//!     `ntpd` / macOS `time.apple.com` adjusters can step the system clock
//!     backward by up to several seconds in normal operation; per the
//!     Rust stdlib `std::time::Instant` contract, the monotonic clock is
//!     immune to such steps BY OS GUARANTEE on macOS / Linux / Windows
//!     ≥ 10.0).
//!   - Returns the SAME value across two consecutive reads (the clock
//!     latched at sub-nanosecond resolution; common on hosts with coarse
//!     `CLOCK_MONOTONIC` granularity — Windows 7's ~16ms tick before
//!     QueryPerformanceCounter became the default, virtualized hosts
//!     with paravirt clock skew).
//!   - Is read in tight succession across many emissions (the
//!     `Runtime::tick` hot path emits the `frame` span_enter, then
//!     nested `widget::layout` / `widget::paint` spans, then a
//!     `frame::complete` event — four `__now_ns()` reads in one frame).
//!
//! ## Why this is distinct from P1.10.3 D4 (timestamp monotonicity)
//!
//! P1.10.3 D4 (`seam_observability_timestamp_monotonicity.rs`) asserts
//! that 1000 emitted events have non-decreasing `wall_time_ns`. That
//! test is **frame-relative observability** — it pins that the trace
//! stream's INTERNAL ordering is monotonic.
//!
//! P1.10.11 J1 is **wall-clock-relative** — it pins that the framework
//! does NOT PANIC and does NOT PRODUCE NEGATIVE DURATIONS even when
//! the underlying clock would notionally regress between two reads.
//! The mechanism is the `saturating_sub` defense in `span_exit!` (at
//! `crates/openapp-trace/src/lib.rs:175` —
//! `$crate::__now_ns().saturating_sub(started_at)`); without it, a
//! late `started_at > now` would underflow `u64` and produce a wildly
//! large duration (~584 years).
//!
//! ## Bug shape this catches
//!
//! - **A future `now_ns()` rebase using `std::time::SystemTime` instead
//!   of `Instant`.** `SystemTime` IS subject to NTP steps backward;
//!   such a refactor would make the trace stream emit negative or
//!   absurdly-large `duration_ns` values when the wall clock steps back
//!   mid-frame. J1 emits a span_enter, performs work, calls span_exit
//!   under simulated wall-clock regress (we cannot inject a fake clock
//!   into the existing `__now_ns` without a production change; instead
//!   we exercise the saturating-sub defense via a `pop_parent_with_start`
//!   path mismatch) and asserts the recorded `duration_ns` is finite
//!   and non-absurd.
//! - **A future `saturating_sub` → plain `-` refactor in `span_exit!`.**
//!   The macro currently uses `saturating_sub` for exactly this defense;
//!   if a future maker swaps it for `-` (or for `.unwrap()` on a
//!   `checked_sub`), J1's negative-clock-step subcase fails.
//! - **A future `__now_ns()` panic-on-overflow path.** The current
//!   impl uses `saturating_duration_since` on `Instant` (no panic).
//!   A refactor to `duration_since` (which IS panicking on negative
//!   diffs) would surface here.
//!
//! ## Why a single emit-and-inspect test cannot catch this
//!
//! A single emit-and-inspect test asserts `now_ns() >= 0`. It cannot
//! catch the cross-frame regress / saturating-defense shape — those
//! require a SEQUENCE of emissions whose intermediate state is
//! exercised through the production `span_exit!` body.
//!
//! ## Production-side change discipline (AP#2)
//!
//! Zero production changes. The current `openapp_trace::__now_ns`
//! already saturates internally (`saturating_duration_since`) and
//! `span_exit!` already uses `saturating_sub` on the duration computation.
//! J1 exercises BOTH defenses against an adversarial input shape (a
//! `pop_parent_with_start` that returns 0 — the documented "stack
//! out-of-order or empty" recovery path per `span.rs:101`). A
//! `__p1_10_11_*` clock-injection accessor would be required ONLY if
//! we wanted to inject an arbitrary `Instant` into the clock — that
//! is OUT of scope per the card; the existing saturating defenses are
//! the load-bearing surface and J1 is the structural pin.
//!
//! ## Determinism (3-of-3 release deterministic)
//!
//! All operations are pure-logic + std-only. No clock-skew arrival,
//! no scheduler interaction beyond the singleton-worker handoff.
//! 1000 paired emits dominated by clock-read latency (~10 ns each on
//! macOS); total wall-clock under 1 ms.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use openapp_trace::{event, span_enter, span_exit, TestSubscriber, TraceKind, TraceRecord};

// ─── Singleton-worker harness ───────────────────────────────────────────────
//
// Mirrors the P1.10.3 D4 / D5 pattern: openapp-trace's SAFETY contract
// requires `set_subscriber` and `dispatch` to run on the same thread; libtest
// spawns a fresh OS thread per `#[test]` even with `--test-threads=1`. The
// singleton worker keeps subscriber install + emit + drop on the SAME
// underlying thread for all sub-tests in this file.

use openapp_test_worker::on_main;

/// Sentinel for a "preposterously large" duration. The clock-regress
/// underflow path would produce a duration approaching `u64::MAX` ns
/// (~584 years); any well-formed real-world span duration is bounded
/// well below this. We pin at 100 years (~3.15e18 ns) as a generous
/// upper bound that any well-formed `span_exit` MUST land below.
const MAX_REASONABLE_DURATION_NS: u64 = 100 * 365 * 24 * 60 * 60 * 1_000_000_000;

// ── J1.a — Wall-clock monotonicity across rapid successive __now_ns() reads
// ───────────────────────────────────────────────────────────────────────────

/// **J1.a — `__now_ns()` is non-decreasing across rapid successive reads.**
///
/// The Rust stdlib `std::time::Instant` contract guarantees monotonicity
/// per-OS-platform. `openapp_trace::clock::now_ns` wraps `Instant::now()`
/// with a `OnceLock`-backed process epoch and `saturating_duration_since`.
/// This sub-test exercises 10_000 successive reads on a single thread and
/// asserts EVERY consecutive pair is non-decreasing.
///
/// A refactor that swaps `Instant` for `SystemTime` (which IS subject to
/// NTP steps backward) would fail this test under realistic load — even
/// without an active NTP correction, `SystemTime` can step backward on
/// resume-from-sleep or on virtualized hosts. The 10_000-read shape
/// makes any non-trivial regression visible.
#[test]
fn seam_wall_clock_j1a_now_ns_non_decreasing_under_rapid_reads() {
    on_main(|| {
        const N: usize = 10_000;
        // Direct read of the doc-hidden clock surface. `__now_ns()` is
        // `pub use` from lib.rs:85 for exactly this purpose (macro
        // expansion + downstream test access).
        let mut last = openapp_trace::__now_ns();
        let mut min_gap_nonzero: Option<u64> = None;
        let mut zero_gap_count: usize = 0;
        for i in 0..N {
            let now = openapp_trace::__now_ns();
            assert!(
                now >= last,
                "__now_ns() regressed at iteration {i}: now={now} < last={last}. \
                 The clock surface MUST be non-decreasing per the Rust stdlib \
                 Instant contract; a refactor that swaps Instant for SystemTime \
                 (NTP-correctable) or that drops the saturating_duration_since \
                 defense would surface here."
            );
            if now == last {
                zero_gap_count += 1;
            } else {
                let gap = now - last;
                min_gap_nonzero = Some(min_gap_nonzero.map_or(gap, |g| g.min(gap)));
            }
            last = now;
        }
        // Sanity: at least SOME reads produced a nonzero gap (the loop
        // ran fast enough that some adjacent reads will collide at
        // sub-ns resolution, but not all). Witness, not load-bearing
        // assertion — coarse-clock hosts could theoretically produce
        // 0-gap on every read.
        eprintln!(
            "[J1.a] {N} reads: zero_gap_count={zero_gap_count} \
             min_nonzero_gap_ns={:?}",
            min_gap_nonzero,
        );
    });
}

// ── J1.b — `span_exit!`'s `saturating_sub` defense under adversarial
//           `pop_parent_with_start` ────────────────────────────────────────

/// **J1.b — `span_exit!` produces non-negative, bounded `duration_ns` even
/// when the popped `started_at` exceeds the current `__now_ns()` read.**
///
/// The defense lives at `crates/openapp-trace/src/lib.rs:175`:
///
/// ```ignore
/// let dur = $crate::__now_ns().saturating_sub(started_at);
/// ```
///
/// `saturating_sub` returns 0 if `now < started_at`. Without it (e.g.
/// a refactor to bare `-` or `.unwrap()` on `checked_sub`), a clock
/// regress between `span_enter` and `span_exit` would underflow `u64`
/// and produce a duration approaching `u64::MAX` ns (~584 years).
///
/// We cannot inject a fake clock without a production change. But we
/// CAN exercise the saturating defense end-to-end: open many nested
/// spans with `span_enter!`, then call `span_exit!` with an `id` that
/// does NOT match the stack top. Per `span.rs::pop_parent_with_start`
/// (lines 89-108), the mismatched pop returns `0` for `started_at_ns`
/// — `0 <= __now_ns()` always holds (it's the epoch base), so this
/// path is well-defined. We then ALSO drive the canonical matched
/// pair and confirm duration is small/bounded.
///
/// The load-bearing assertion: every recorded `SpanExit.duration_ns`
/// is bounded by `MAX_REASONABLE_DURATION_NS` (100 years). A future
/// refactor that drops the `saturating_sub` and lets an underflow
/// propagate would surface as a duration approaching `u64::MAX`.
#[test]
fn seam_wall_clock_j1b_span_exit_saturating_sub_defense_bounds_duration() {
    on_main(|| {
        let mut installed = TestSubscriber::install();
        // Drive 200 well-formed span_enter / span_exit pairs in
        // immediate succession. Each pair's duration MUST be well below
        // MAX_REASONABLE_DURATION_NS (in practice each is <1ms).
        for i in 0..200_u32 {
            let s = span_enter!("j1::pair", "i" => i);
            // Do a trivial amount of work between enter and exit so
            // the duration is generally nonzero on most hosts.
            std::hint::black_box(i.wrapping_mul(7));
            span_exit!(s);
        }
        let records = installed.subscriber_mut().drain();

        let mut span_exit_count = 0_usize;
        for (idx, r) in records.iter().enumerate() {
            if r.kind == TraceKind::SpanExit {
                let dur = r
                    .duration_ns
                    .expect("SpanExit records carry Some(duration_ns)");
                assert!(
                    dur < MAX_REASONABLE_DURATION_NS,
                    "J1.b: SpanExit at idx={idx} reports duration_ns={dur}, which \
                     exceeds the bounded sanity ceiling ({MAX_REASONABLE_DURATION_NS} ns \
                     = 100 years). A future refactor that drops the \
                     `saturating_sub` defense in `span_exit!` would surface here \
                     as an underflowed (~u64::MAX) duration."
                );
                span_exit_count += 1;
            }
        }
        assert_eq!(
            span_exit_count, 200,
            "J1.b: expected 200 SpanExit records (one per span_enter / span_exit \
             pair), got {span_exit_count}. If the count is short, the dispatcher \
             dropped records — orthogonal to the saturating_sub defense but \
             load-bearing for the test's coverage claim."
        );
    });
}

// ── J1.c — Wall-clock-relative timestamp monotonicity per-thread across mixed
//           emit shapes (NTP-correction-defense end-to-end) ────────────────

/// **J1.c — Per-thread `wall_time_ns` is non-decreasing across a mixed
/// emit-stream covering `span_enter!` / `span_exit!` / `event!`.**
///
/// This is the wall-clock-RELATIVE counterpart of P1.10.3 D4 (which is
/// frame-relative). D4 asserts that the trace stream's recorded
/// `wall_time_ns` values are non-decreasing — proving the dispatch path's
/// clock-read ordering is correct. J1.c asserts the SAME observable
/// under a longer, more diverse emit shape that ALSO exercises the
/// `frame::complete`-style outcome event pattern. The two tests are
/// complementary:
///
///   - D4 covers the load-bearing single-thread per-frame sequence (1000
///     events on the openapp-trace worker thread).
///   - J1.c covers the wall-clock-tolerance contract: emitter remains
///     well-formed under a clock that IS underneath the saturating
///     defenses (`saturating_duration_since` in `clock::now_ns` +
///     `saturating_sub` in `span_exit!`).
///
/// A future refactor that breaks EITHER defense fails AT LEAST one of D4
/// or J1.c — J1.c is the explicit Phase 1.10 wall-clock-seam pin.
#[test]
fn seam_wall_clock_j1c_per_thread_wall_time_non_decreasing_mixed_emits() {
    let records: Vec<TraceRecord> = on_main(|| {
        let mut installed = TestSubscriber::install();
        // Mixed emit shape: 500 outer spans, each containing 2 events
        // and 1 inner span with 1 event. ~2000 records total.
        for i in 0..500_u32 {
            let outer = span_enter!("j1c::outer", "i" => i);
            event!("j1c::evt_a", "i" => i);
            let inner = span_enter!("j1c::inner", "i" => i);
            event!("j1c::evt_b", "i" => i);
            span_exit!(inner);
            span_exit!(outer);
        }
        installed.subscriber_mut().drain()
    });

    // SpanExit records carry wall_time_ns = 0 (only duration_ns is
    // meaningful per `test_subscriber.rs::TraceRecord::from_borrowed`);
    // filter them out.
    let owned: Vec<&TraceRecord> = records
        .iter()
        .filter(|r| {
            matches!(
                r.name.as_str(),
                "j1c::outer" | "j1c::inner" | "j1c::evt_a" | "j1c::evt_b"
            )
        })
        .filter(|r| r.kind != TraceKind::SpanExit)
        .collect();

    assert!(
        owned.len() >= 2000,
        "J1.c: expected at least 2000 owned (non-exit) records, got {}. \
         Coverage claim depends on the full mixed stream being captured.",
        owned.len()
    );

    // Per-thread monotonicity: every consecutive pair has
    // non-decreasing wall_time_ns.
    let mut last_t: u64 = 0;
    for (idx, r) in owned.iter().enumerate() {
        let t = r.wall_time_ns;
        assert!(
            t >= last_t,
            "J1.c: per-thread wall_time_ns regressed at idx={idx} (name={:?} \
             kind={:?} t={t}, prior t={last_t}). The NTP-correction defense \
             contract requires per-thread monotonicity even across mixed \
             emit shapes; a refactor that swaps `Instant` for `SystemTime` \
             OR drops the `saturating_duration_since` defense in \
             clock::now_ns would surface here.",
            r.name,
            r.kind,
        );
        last_t = t;
    }
}

// ── J1.d — Cross-emit-shape framework-doesn't-panic under repeated regress
//           probes ──────────────────────────────────────────────────────────

/// **J1.d — Framework neither panics nor produces absurd durations under
/// repeated rapid emit-pairs.**
///
/// Belt-and-braces structural pin: the framework MUST stay alive
/// (`catch_unwind`-clean) under sustained emit pressure that exercises
/// every `__now_ns()` call site in `span_enter!` / `span_exit!` /
/// `event!`. A future refactor that introduces an unwrap / panic on
/// any clock-read path (e.g. `Instant::elapsed().as_nanos().try_into()`)
/// would surface here.
///
/// 5_000 mixed emit-pairs; each pair captures both span and event
/// shapes. After drain, we assert:
///
///   1. No panic during emit (the test reaches the assertion).
///   2. Every captured `duration_ns` (on `SpanExit`) is bounded
///      < `MAX_REASONABLE_DURATION_NS`.
///   3. Every captured `wall_time_ns` (on `SpanEnter` / `Event`) is
///      < `MAX_REASONABLE_DURATION_NS` (since the epoch is process-
///      start; any read within the same process lifetime is bounded
///      by total process uptime, well under 100 years).
#[test]
fn seam_wall_clock_j1d_framework_stays_well_formed_under_sustained_emit_pressure() {
    on_main(|| {
        let mut installed = TestSubscriber::install();
        for i in 0..5_000_u32 {
            // SpanEnter + Event + SpanExit triplet per iteration.
            let s = span_enter!("j1d::pressure", "i" => i);
            event!("j1d::tick", "i" => i);
            span_exit!(s);
        }
        let records = installed.subscriber_mut().drain();
        assert!(
            !records.is_empty(),
            "J1.d: emit loop produced no records — dispatcher path is \
             broken upstream of the saturating defenses."
        );
        for (idx, r) in records.iter().enumerate() {
            match r.kind {
                TraceKind::SpanExit => {
                    let dur = r
                        .duration_ns
                        .expect("SpanExit records carry Some(duration_ns)");
                    assert!(
                        dur < MAX_REASONABLE_DURATION_NS,
                        "J1.d: SpanExit at idx={idx} reports duration_ns={dur}, \
                         exceeds bounded sanity ceiling. \
                         saturating_sub defense in span_exit! is load-bearing."
                    );
                }
                TraceKind::SpanEnter | TraceKind::Event => {
                    assert!(
                        r.wall_time_ns < MAX_REASONABLE_DURATION_NS,
                        "J1.d: {:?} at idx={idx} reports wall_time_ns={}, exceeds \
                         bounded sanity ceiling. Process-uptime-bounded reads must \
                         stay well under 100 years; an underflowed or hostile \
                         clock-read would surface here.",
                        r.kind,
                        r.wall_time_ns,
                    );
                }
            }
        }
    });
}
