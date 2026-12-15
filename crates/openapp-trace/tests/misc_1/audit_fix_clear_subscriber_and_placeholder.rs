//! Audit-fix 2026-06-10 — behavioral pins for the two trace-primitive
//! defects closed in the same change:
//!
//! 1. **`clear_subscriber` + RAII restore-to-empty (deficiency T2).**
//!    Before the fix there was no way to return the global slot to the
//!    empty state: `InstalledTestSubscriber::drop` leaked an inert no-op
//!    subscriber when there was no prior subscriber, leaving
//!    `is_active()` true for the rest of the process. Post-fix, the
//!    guard's `Drop` calls `clear_subscriber()` and `is_active()`
//!    returns to `false`.
//!
//! 2. **Reserved inactive placeholder + exit-side recognition
//!    (deficiency T3).** Before the fix, `span_enter!` under an empty
//!    slot returned placeholder id `1` — colliding with the FIRST real
//!    allocated span id — and a subscriber installed between the enter
//!    and the exit (the canonical DevTools `Cmd-Shift-I` flow) observed
//!    an orphan `SpanExit { id: 1, duration ≈ process uptime }`.
//!    Post-fix the placeholder is `u64::MAX` (top of the reserved
//!    high-bit range) and `span_exit!` drops it before popping or
//!    dispatching.
//!
//! 3. **Blind-pop duration saturation.** `pop_parent_with_start`'s
//!    mismatch arm returned `0`, which the old comment claimed yields a
//!    "0 duration" — but `now - 0 = now`, i.e. the full process uptime.
//!    Post-fix the mismatch arm returns `u64::MAX` so the exit-side
//!    `saturating_sub` genuinely yields 0.
//!
//! All assertions run inside ONE `#[test]` fn: the openapp-trace SAFETY
//! contract requires `set_subscriber` / `clear_subscriber` / `dispatch`
//! on one thread, and libtest gives each `#[test]` its own thread — a
//! single test fn in its own integration binary (own process) sidesteps
//! the relay harness the multi-test files need, and guarantees a fresh
//! (null) slot at the start.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use openapp_trace::{
    clear_subscriber, event, is_active, set_subscriber, span_enter, span_exit, Subscriber,
    TestSubscriber, Trace, TraceKind,
};

#[test]
fn clear_subscriber_and_inactive_placeholder_semantics() {
    // ── Fresh-process baseline ──────────────────────────────────────────
    assert!(
        !is_active(),
        "fresh process must start with an empty slot (§15.2 polarity)"
    );
    assert!(
        clear_subscriber().is_none(),
        "clear_subscriber on an empty slot returns None"
    );

    // ── T3: install-mid-span emits NO orphan SpanExit ───────────────────
    // Enter a span while NO subscriber is installed → placeholder id.
    let straddling = span_enter!("audit::straddle");

    {
        let mut guard = TestSubscriber::install();
        assert!(is_active(), "is_active() true after install");

        // The straddling span's exit runs with a subscriber NOW installed.
        // Pre-fix: dispatched SpanExit { id: 1, duration ≈ uptime }.
        // Post-fix: recognized as the reserved placeholder and dropped.
        span_exit!(straddling);
        assert_eq!(
            guard.subscriber().len(),
            0,
            "a span entered while inactive must NOT produce any record on \
             exit, even though a subscriber is installed now \
             (install-mid-span; pre-fix this was an orphan SpanExit with \
             id=1 and an uptime-scale duration)"
        );

        // A real pair still round-trips normally under the same subscriber.
        let real = span_enter!("audit::real");
        event!("audit::inner_evt");
        span_exit!(real);
        let records = guard.subscriber_mut().drain();
        assert_eq!(records.len(), 3, "SpanEnter + Event + SpanExit expected");
        assert_eq!(records[0].kind, TraceKind::SpanEnter);
        assert_eq!(records[2].kind, TraceKind::SpanExit);
        assert_eq!(
            records[0].id, records[2].id,
            "exit must carry the enter's id"
        );
        // The real id must not be the reserved placeholder value.
        assert_ne!(
            records[0].id.expect("SpanEnter carries an id").as_u64(),
            u64::MAX,
            "real allocations never mint the reserved placeholder"
        );

        // ── #3: out-of-order (blind-pop) exits saturate to duration 0 ────
        let a = span_enter!("audit::lifo_a");
        let b = span_enter!("audit::lifo_b");
        // Exit A while B is on top: mismatch → blind pop → duration MUST
        // be 0 (pre-fix it was `now - 0` ≈ process uptime).
        span_exit!(a);
        span_exit!(b); // top is now A → also a mismatch → also 0.
        let lifo = guard.subscriber_mut().drain();
        let exit_durations: Vec<u64> = lifo
            .iter()
            .filter(|r| r.kind == TraceKind::SpanExit)
            .map(|r| r.duration_ns.expect("SpanExit carries duration"))
            .collect();
        assert_eq!(exit_durations.len(), 2);
        for (i, dur) in exit_durations.iter().enumerate() {
            assert_eq!(
                *dur, 0,
                "mismatched (out-of-order) span_exit #{i} must report a \
                 saturated 0 duration, not the process uptime; got {dur}ns"
            );
        }

        // ── T2: guard drop restores the EMPTY slot ──────────────────────
        // `guard` had no prior subscriber; dropping it (end of scope) must
        // return the slot to empty rather than leak an inert subscriber.
    }
    assert!(
        !is_active(),
        "InstalledTestSubscriber::drop with no prior subscriber must \
         restore the EMPTY slot (is_active() == false) — pre-fix it leaked \
         an inert no-op subscriber and is_active() stayed true forever"
    );

    // ── clear_subscriber returns the installed subscriber ───────────────
    struct Inert;
    impl Subscriber for Inert {
        fn on_trace(&mut self, _: Trace<'_>) {}
    }
    let prior = set_subscriber(Box::new(Inert));
    assert!(prior.is_none(), "slot was empty before this install");
    assert!(is_active());
    let removed = clear_subscriber();
    assert!(
        removed.is_some(),
        "clear_subscriber must return the subscriber it removed"
    );
    assert!(!is_active(), "slot must be empty after clear_subscriber");
}
