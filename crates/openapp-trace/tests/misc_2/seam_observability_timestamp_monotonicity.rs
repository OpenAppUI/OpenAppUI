//! **P1.10.3 D4 — Trace event timestamp monotonicity.**
//!
//! ## What this test pins
//!
//! Within a single thread's emission sequence, the recorded
//! `wall_time_ns` values across `SpanEnter` and `Event` records
//! MUST be non-decreasing. The clock used by the emit macros is
//! `clock::now_ns()` which is itself anchored to a process-start
//! `Instant` (monotonic per the Rust stdlib contract); a recorded
//! sequence that is non-monotonic implies a regression in the
//! dispatch path's clock-read ordering.
//!
//! ## Why "per-thread monotonic" is the right framing
//!
//! Across threads, even a strictly-monotonic clock can produce
//! interleaved emissions whose recorded order does not match
//! global wall-clock order (the OS scheduler determines who runs
//! when). Per-thread, the emit path is a sequence of:
//!
//! ```text
//! load is_active() → alloc_span_id (or no-op for events) →
//! current_parent → now_ns() → build fields slice → dispatch
//! ```
//!
//! Each step happens before the next on the SAME thread; the
//! `now_ns()` reads in two consecutive emits on the same thread
//! produce non-decreasing values per the underlying `Instant`'s
//! monotonic guarantee.
//!
//! Per ARCH §15.2, openapp-trace emission is single-threaded
//! anyway (main-thread-only), so "per-thread monotonic" is
//! effectively "process-wide monotonic for the recorded stream"
//! in normal usage.
//!
//! ## Bug shape this catches
//!
//! - **Subscriber implementations that timestamp at write rather
//!   than emit.** A subscriber that lazily stamps records on flush
//!   (rather than capturing the `wall_time_ns` carried on the
//!   borrow-form `Trace<'_>`) introduces a write-time clock read
//!   that races the emit-time clock read. Such a subscriber would
//!   record non-monotonic timestamps under any I/O latency. The
//!   `TestSubscriber` correctly captures the emit-time
//!   `wall_time_ns` from the borrow form; D4 verifies the
//!   captured stream IS monotonic, witnessing the correct path.
//! - **Macro refactor that re-reads `now_ns()` after `__dispatch`
//!   instead of before.** Such a refactor would cause a
//!   subsequent emit's `wall_time_ns` to potentially be earlier
//!   than the prior emit's recorded value (the prior dispatch's
//!   subscriber `on_trace` body might be slow; the second
//!   re-reads at the END of the second emit's expansion, which
//!   could be before the first read if the read order inverts).
//!   D4 emits 1000 events and asserts the full sequence is
//!   monotonic.
//! - **Clock-rebase race in `clock::EPOCH`.** The first call to
//!   `now_ns()` lazily initializes the `OnceLock<Instant>` epoch.
//!   A bug where two concurrent first-calls produce different
//!   epoch values (which `OnceLock` guards against, but a refactor
//!   could break) would yield a discontinuity in subsequent
//!   `now_ns()` reads. D4 indirectly witnesses by asserting all
//!   captured timestamps are monotonic from event 0 onward.
//!
//! ## Bug shape this catches that single-event tests can't
//!
//! A single emit-and-inspect test asserts `now_ns() >= 0`. It
//! cannot catch the clock-drift / re-read-ordering / rebase-race
//! bug shapes — those require a SEQUENCE of emissions whose
//! recorded times are inspected as a series.
//!
//! ## Determinism (3-of-3 release deterministic)
//!
//! 1000 events on a single thread is dominated by clock-read
//! latency (~10 ns each on macOS) — total wall-clock under 1 ms;
//! no scheduler interaction; deterministic across reruns.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use openapp_trace::{event, span_enter, span_exit, TestSubscriber, TraceKind, TraceRecord};

// ─── Singleton-worker harness ───────────────────────────────────────────────

use openapp_test_worker::on_main;

/// **D4 — full-sequence per-thread timestamp monotonicity.**
///
/// Emits 1000 mixed events + spans on the worker thread, then
/// inspects the recorded stream and asserts every consecutive
/// pair has non-decreasing `wall_time_ns`.
#[test]
fn seam_observability_timestamp_monotonicity_full_sequence() {
    const N: u32 = 1000;

    let records = on_main(|| {
        let mut installed = TestSubscriber::install();

        // Burn through 1000 events. Mix in some span enters/exits
        // every 50 events to exercise the SpanEnter timestamp path
        // (which uses the same `__now_ns()` call as `event!`).
        for i in 0..N {
            if i % 50 == 0 {
                let s = span_enter!("d4::burst", "i" => i);
                event!("d4::tick", "i" => i);
                span_exit!(s);
            } else {
                event!("d4::tick", "i" => i);
            }
        }

        installed.subscriber_mut().drain()
    });

    // Filter to records this test owns. SpanExit records carry
    // wall_time_ns = 0 (only duration_ns is meaningful per
    // `test_subscriber.rs`'s `from_borrowed`); skip them in the
    // monotonicity walk.
    let owned: Vec<&TraceRecord> = records
        .iter()
        .filter(|r| matches!(r.name.as_str(), "d4::tick" | "d4::burst"))
        .filter(|r| r.kind != TraceKind::SpanExit)
        .collect();

    assert!(
        owned.len() >= N as usize,
        "expected at least {N} owned records, got {}",
        owned.len()
    );

    let mut last_t: u64 = 0;
    let mut last_idx: usize = 0;
    for (idx, r) in owned.iter().enumerate() {
        let t = r.wall_time_ns;
        assert!(
            t >= last_t,
            "timestamp monotonicity violated at idx={idx} ({:?} t={t}) — \
             prior idx={last_idx} t={last_t}. Per-thread emit-time \
             clock reads must be non-decreasing; a regression in \
             clock::now_ns() ordering or a subscriber that timestamps \
             at write would surface here.",
            r.name,
        );
        last_t = t;
        last_idx = idx;
    }
}

/// **D4 — adjacent-pair stability across `SpanEnter` + immediate
/// `Event`.**
///
/// A focused regression target: when a `span_enter!` is
/// immediately followed by an `event!` on the same thread, the
/// recorded `wall_time_ns` of the event is `>=` the SpanEnter's
/// `wall_time_ns`. This is the canonical pattern (open span,
/// emit something inside) and catches a narrow re-ordering bug
/// shape where the macro expansion accidentally moves the
/// `__now_ns()` call AFTER the `__dispatch` call (so the
/// recorded SpanEnter timestamp would be later than the
/// subsequent event's timestamp captured by a fresh-read).
#[test]
fn seam_observability_timestamp_span_enter_then_event_adjacent_pair_monotonic() {
    let records = on_main(|| {
        let mut installed = TestSubscriber::install();

        // 100 SpanEnter+Event adjacent pairs.
        for i in 0..100_u32 {
            let s = span_enter!("d4::pair_outer", "i" => i);
            event!("d4::pair_inner", "i" => i);
            span_exit!(s);
        }

        installed.subscriber_mut().drain()
    });

    // Walk records in capture order, identifying SpanEnter("d4::pair_outer")
    // records and asserting the IMMEDIATELY-following Event has
    // a non-decreasing `wall_time_ns`.
    let mut pair_count = 0;
    let owned: Vec<&TraceRecord> = records
        .iter()
        .filter(|r| matches!(r.name.as_str(), "d4::pair_outer" | "d4::pair_inner"))
        .collect();

    let mut idx = 0;
    while idx < owned.len() {
        let r = owned[idx];
        if r.kind == TraceKind::SpanEnter && r.name == "d4::pair_outer" {
            // Find the subsequent Event d4::pair_inner.
            let next_event = owned
                .iter()
                .skip(idx + 1)
                .find(|r| r.kind == TraceKind::Event && r.name == "d4::pair_inner");
            if let Some(ev) = next_event {
                assert!(
                    ev.wall_time_ns >= r.wall_time_ns,
                    "adjacent pair: event t={ev_t} < SpanEnter t={se_t} \
                     (pair #{pair_count}). The macro expansion order \
                     `now_ns() → push_parent → dispatch` must hold; a \
                     refactor that re-reads now_ns() after dispatch \
                     would invert this.",
                    ev_t = ev.wall_time_ns,
                    se_t = r.wall_time_ns,
                );
                pair_count += 1;
            }
        }
        idx += 1;
    }

    assert!(
        pair_count >= 100,
        "expected at least 100 paired SpanEnter→Event records, got {pair_count}"
    );
}
