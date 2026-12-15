//! **P4.7c Option A — per-window WAKE attribution of the conservative
//! GLOBAL `pending_paint` flag (signals layer).** INTENTIONAL RED at HEAD.
//!
//! EXPECTED TO FAIL (compile-RED) until the flameflood Option-A
//! pending-paint attribution lands — `mark_pending_paint_for` /
//! `owner_has_pending_paint` and the `PENDING_PAINT_OWNERS` /
//! `PENDING_PAINT_GLOBAL_BROADCAST` lockstep do not yet exist.
//!
//! # The gap this pins (at the layer that owns it)
//!
//! `mark_pending_paint()` (`runtime.rs:296`) sets ONE process-global bool
//! `Graph::pending_paint`, with NO window attribution. `app.rs`
//! `window_needs_redraw` arm(1) reads that global via `has_pending_paint()`,
//! so a pseudo-state (HOVER / PRESS / FOCUS) or model-mutation paint in
//! window X force-wakes EVERY window — the cross-window spurious wake the
//! flameflood bug exhibits live. Option A makes the wake per-window by
//! tracking WHICH owner owes the paint in a `PENDING_PAINT_OWNERS` set
//! (the complement of `PENDING_SIGNAL_KEYS`, which attributes the
//! signal-dirty arm), with a `PENDING_PAINT_GLOBAL_BROADCAST` fallback for
//! genuinely-unattributable marks.
//!
//! # The invariants pinned here (all band-aid-immune: they read the
//!   production `owner_has_pending_paint` / `has_pending` surfaces, never a
//!   per-test flag)
//!
//! 1. **OWNER ATTRIBUTION.** `mark_pending_paint_for(owner)` ⇒
//!    `owner_has_pending_paint(owner) == true` AND a DIFFERENT owner reads
//!    `false`. The attributed twin sets `pending_paint=true` too, so the
//!    UNCHANGED `has_pending()` NextWake gate still schedules `Soon`.
//! 2. **LOCKSTEP-CLEAR (no skew).** A `flush()` clears
//!    `PENDING_PAINT_OWNERS` AND `graph.pending_paint` TOGETHER — after a
//!    flush BOTH `owner_has_pending_paint(owner) == false` AND
//!    `has_pending() == false`. `pending_paint==true` must NEVER coexist
//!    with an empty owner set (that would busy-spin: NextWake stays `Soon`
//!    while `window_needs_redraw` returns false for every window). A
//!    second owner proves one flush drains the whole set.
//! 3. **CONSERVATIVE FALLBACK.** A bare `mark_pending_paint()` with NO
//!    ambient owner sets `PENDING_PAINT_GLOBAL_BROADCAST`, so
//!    `owner_has_pending_paint(ANY)` returns `true` (the pre-fix wake-all,
//!    reserved for the genuinely-unattributable case), and that bit clears
//!    in the SAME flush lockstep.
//!
//! AP#18: reverting the Option-A attribution re-REDs this witness.
//!
//! DO NOT `#[ignore]` or delete this test — it is the unit-layer ship-gate
//! for the per-window pending-paint attribution invariant the cross-window
//! devtools redx exercises end-to-end.
//!
//! **Harness.** Singleton-worker mirror (`runtime.rs:869-916`): the signals
//! runtime is main-thread-pinned (`assert_main_thread`), and a fresh cargo
//! test thread is NOT the captured main thread, so every runtime touch is
//! routed through ONE persistent worker. Run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use openapp_signals::SignalRuntime;

// ── Singleton main-thread worker (P1.1 thread-affinity routing) ───────

use openapp_test_worker::on_main;

/// Two opaque window owner tokens (mirror `window.raw().get()` — distinct
/// `NonZeroU64` raw ids). Deliberately not `1`/`2` so a maker cannot
/// hard-code a single owner.
const OWNER_7: u64 = 7;
const OWNER_9: u64 = 9;
/// A third owner that NEVER owes a paint in arm 1 — proves attribution is
/// keyed on the opaque id with no pairwise interaction.
const OWNER_42: u64 = 42;

// ════════════════════════════════════════════════════════════════════════
//  Arm 1 — OWNER ATTRIBUTION + LOCKSTEP-CLEAR (no skew).
// ════════════════════════════════════════════════════════════════════════

/// `mark_pending_paint_for(owner)` attributes the conservative-global
/// pending-paint flag to exactly `owner`; a flush clears the owner set AND
/// `graph.pending_paint` together (never owners-empty-while-pending true).
#[test]
fn mark_pending_paint_for_attributes_owner_and_flush_clears_in_lockstep() {
    on_main(|| {
        // Drain any cross-test residue from the persistent worker thread
        // before measuring the baseline (the runtime is process-global per
        // thread and the worker persists across tests).
        SignalRuntime::flush();

        // Baseline: graph fully quiescent — no owner owes a paint and the
        // NextWake gate is down.
        assert!(
            !SignalRuntime::owner_has_pending_paint(OWNER_7),
            "[baseline] after a flush no owner may owe a paint (owner 7)"
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(OWNER_9),
            "[baseline] after a flush no owner may owe a paint (owner 9)"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "[baseline] after a flush with no outstanding work has_pending() \
             MUST be false"
        );

        // Attribute a pending paint to owner 7 ONLY.
        SignalRuntime::mark_pending_paint_for(OWNER_7);

        // (1) OWNER ATTRIBUTION: owner 7 owes a paint; owners 9 and 42 do
        // NOT — the wake is now per-window, not all-windows.
        assert!(
            SignalRuntime::owner_has_pending_paint(OWNER_7),
            "OWNER ATTRIBUTION (LOAD-BEARING): mark_pending_paint_for(7) MUST \
             make owner_has_pending_paint(7) true — owner 7 owes the paint."
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(OWNER_9),
            "OWNER ATTRIBUTION (band-aid-immune): a DIFFERENT owner (9) MUST \
             read false — mark_pending_paint_for(7) attributes the global \
             pending_paint flag to owner 7 ALONE, so window 9 is NOT woken. \
             Pre-fix the un-attributed global wakes every window (this is the \
             cross-window spurious wake)."
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(OWNER_42),
            "OWNER ATTRIBUTION: a third unrelated owner (42) MUST also read \
             false — owner_has_pending_paint keys on the opaque u64 id with no \
             pairwise interaction between owners."
        );

        // (1b) NEXTWAKE UNCHANGED: the attributed twin still sets
        // graph.pending_paint, so the GLOBAL has_pending() gate (which
        // about_to_wait reads to schedule NextWake::Soon) still fires while
        // ANY window owes a paint. mark_pending_paint_for must NOT silently
        // drop the schedule.
        assert!(
            SignalRuntime::has_pending(),
            "NEXTWAKE UNCHANGED: mark_pending_paint_for(7) MUST also set the \
             global pending_paint flag so has_pending() returns true — else \
             NextWake never schedules Soon and the owed paint is never drawn."
        );

        // A second owner also owes a paint — proves one flush drains the
        // whole set, not just one entry.
        SignalRuntime::mark_pending_paint_for(OWNER_9);
        assert!(
            SignalRuntime::owner_has_pending_paint(OWNER_9),
            "OWNER ATTRIBUTION: after mark_pending_paint_for(9), owner 9 owes \
             a paint too."
        );
        assert!(
            SignalRuntime::owner_has_pending_paint(OWNER_7),
            "OWNER-INDEPENDENCE: marking owner 9 must not clear owner 7's \
             pending paint — N owners get independent set entries."
        );

        // (2) LOCKSTEP-CLEAR: a single flush drains PENDING_PAINT_OWNERS and
        // graph.pending_paint TOGETHER — no skew.
        SignalRuntime::flush();

        assert!(
            !SignalRuntime::owner_has_pending_paint(OWNER_7),
            "LOCKSTEP-CLEAR: a flush MUST clear owner 7 from \
             PENDING_PAINT_OWNERS."
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(OWNER_9),
            "LOCKSTEP-CLEAR: the SAME flush MUST clear owner 9 too — one \
             flush drains the whole owner set."
        );
        assert!(
            !SignalRuntime::has_pending(),
            "LOCKSTEP-CLEAR (no busy-spin): the SAME flush that cleared the \
             owner set MUST also clear graph.pending_paint, so has_pending() \
             returns false. pending_paint==true must NEVER coexist with an \
             empty owner set — that would keep NextWake::Soon spinning while \
             window_needs_redraw returns false for EVERY window."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Arm 2 — CONSERVATIVE GLOBAL-BROADCAST FALLBACK.
// ════════════════════════════════════════════════════════════════════════

/// A bare `mark_pending_paint()` with NO ambient owner sets the
/// global-broadcast bit, so `owner_has_pending_paint(ANY)` is `true` (the
/// pre-fix wake-all, reserved for the genuinely-unattributable case), and
/// the bit clears in the SAME flush lockstep.
#[test]
fn bare_mark_pending_paint_sets_global_broadcast_cleared_by_flush() {
    on_main(|| {
        SignalRuntime::flush();

        // Baseline: no broadcast outstanding — arbitrary owners read false.
        assert!(
            !SignalRuntime::owner_has_pending_paint(OWNER_7),
            "[baseline] after a flush, owner 7 owes no paint"
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(OWNER_42),
            "[baseline] after a flush, owner 42 owes no paint"
        );

        // The bare global wake, NO ambient subscription-owner scope active
        // (genuinely-unattributable: a timer / async callback outside any
        // layout / paint / dispatch scope).
        SignalRuntime::mark_pending_paint();

        // CONSERVATIVE FALLBACK: with no owner to attribute to, the
        // broadcast bit wakes EVERY window — owner_has_pending_paint returns
        // true for ANY owner so no owed paint is silently dropped.
        assert!(
            SignalRuntime::owner_has_pending_paint(OWNER_7),
            "CONSERVATIVE FALLBACK (LOAD-BEARING): a bare mark_pending_paint() \
             with NO ambient owner MUST set the global-broadcast bit so \
             owner_has_pending_paint(7) is true — the pre-fix wake-all that \
             keeps a genuinely-unattributable mark from being silently \
             dropped."
        );
        assert!(
            SignalRuntime::owner_has_pending_paint(OWNER_42),
            "CONSERVATIVE FALLBACK: the broadcast wakes EVERY window — owner \
             42 (never explicitly marked) also reads true while the bit is set."
        );
        assert!(
            SignalRuntime::has_pending(),
            "NEXTWAKE UNCHANGED: the bare mark_pending_paint() still sets the \
             global pending_paint flag so has_pending() returns true."
        );

        // The broadcast bit clears in the SAME flush lockstep as the owner
        // set + graph.pending_paint.
        SignalRuntime::flush();

        assert!(
            !SignalRuntime::owner_has_pending_paint(OWNER_7),
            "LOCKSTEP-CLEAR: a flush MUST clear the global-broadcast bit — \
             owner 7 no longer owes a paint."
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(OWNER_42),
            "LOCKSTEP-CLEAR: the broadcast bit is cleared for every owner by \
             the one flush."
        );
        assert!(
            !SignalRuntime::has_pending(),
            "LOCKSTEP-CLEAR (no busy-spin): the broadcast bit and \
             graph.pending_paint clear together, so has_pending() is false."
        );
    });
}
