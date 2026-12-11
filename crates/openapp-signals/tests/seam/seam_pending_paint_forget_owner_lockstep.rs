//!
//! **N5 fix-tail — `forget_owner` must not strand the GLOBAL
//! pending-paint gate over an EMPTY owner set.** INTENTIONAL RED at HEAD
//! (before the fix in this commit).
//!
//! # The invariant
//!
//! `SignalRuntime::flush_for` (adversarial finding N5, commit 3ec60e179)
//! documents the rule this file pins, in its own source comment:
//!
//! > `pending_paint == true` must NEVER coexist with both an empty
//! > `PENDING_PAINT_OWNERS` AND a cleared broadcast bit (that would
//! > busy-spin: the unchanged `has_pending()` NextWake gate keeps
//! > scheduling `Soon` while `owner_has_pending_paint` returns false for
//! > every window, so no window ever draws to drain it).
//!
//! `flush_for` honours that rule in BOTH directions — it re-raises the
//! global flag iff a mark owed to another window survived, and leaves it
//! down when the set empties. The SECOND way an owner leaves the set does
//! not: `forget_owner` (the window-teardown scrub the host
//! calls from `WidgetApp::on_window_close`) removes the entry and
//! deliberately touches nothing else. Remove the LAST owner that way and
//! the runtime lands in exactly the state the comment above calls
//! impossible:
//!
//! * `has_pending()` / `has_pending_paint()` → `true` (the `NextWake` gate
//!   keeps scheduling `Soon`), and
//! * `owner_has_pending_paint(w)` → `false` for EVERY window, so
//!   `window_needs_redraw` refuses to draw any of them, so no `flush_for`
//!   ever runs to drain the flag.
//!
//! That is a permanent idle busy-spin, reached by the most ordinary
//! multi-window sequence there is: a window is told to repaint and is then
//! closed before it draws (a click that closes its own window; an app
//! teardown that closes a window with pseudo-state pending).
//!
//! # Band-aid immunity
//!
//! Every assertion reads a PRODUCTION surface (`has_pending`,
//! `has_pending_paint`, `owner_has_pending_paint`) — never a test-only
//! flag. Arms 2 and 3 forbid the trivial band-aid "make
//! `forget_owner` clear the global flag unconditionally":
//! a mark owed to a SURVIVING window (arm 2) and an outstanding
//! wake-all broadcast (arm 3) must each keep the gate UP, or the scrub
//! silently converts the busy-spin into a LOST frame — the opposite skew,
//! equally forbidden by the same comment.
//!
//! AP#18: reverting the `forget_owner` lockstep re-REDs arms 1
//! AND 2 — measured, `1 passed, 2 failed`. Arm 2 is primarily the over-reach
//! guard (a scrub must not lower the gate while a SURVIVOR still owes a
//! paint), but it then scrubs that survivor too and asserts the same
//! last-owner property arm 1 pins, so the revert takes it down as well. Arm 3
//! is the one that stays green: its `!has_pending()` assertion comes *after* a
//! `flush()`, which drains the flag through the ordinary path the revert does
//! not touch.
//!
//! DO NOT `#[ignore]` or delete this test.
//!
//! **Harness.** Singleton-worker mirror of
//! `seam_pending_paint_owner_lockstep.rs`: the signals runtime is
//! main-thread-pinned (`assert_main_thread`) and a fresh cargo test thread
//! is not the captured main thread, so every runtime touch is routed
//! through ONE persistent worker; each `on_main` job runs to completion
//! before the next starts, so the arms never interleave.

#![forbid(unsafe_code)]

use openapp_signals::SignalRuntime;

// ── Singleton main-thread worker (P1.1 thread-affinity routing) ───────

use openapp_test_worker::on_main;

/// Opaque window owner tokens (mirror `window.raw().get()`). Deliberately
/// not `1`/`2` so a maker cannot hard-code a single owner.
const WINDOW_DOOMED: u64 = 0x5E7;
const WINDOW_LIVE: u64 = 0x5E9;
/// A window that NEVER owes a paint in any arm.
const WINDOW_BYSTANDER: u64 = 0x5EF;

// ════════════════════════════════════════════════════════════════════════
//  Arm 1 — THE INVARIANT. Scrubbing the LAST owner lowers the global gate.
// ════════════════════════════════════════════════════════════════════════

/// A window owes a paint and is destroyed before it draws. After the
/// teardown scrub NOTHING owes a paint — so the `NextWake` gate must be
/// down. `pending_paint == true` over an empty owner set with no broadcast
/// is the documented-impossible busy-spin state.
#[test]
fn forget_of_the_last_owner_lowers_the_global_pending_paint_gate() {
    on_main(|| {
        // Quiesce whatever a sibling arm left on this worker thread.
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[baseline] a flush with no outstanding work leaves has_pending() \
             false"
        );

        // The window is told to repaint…
        SignalRuntime::mark_pending_paint_for(WINDOW_DOOMED);
        assert!(
            SignalRuntime::owner_has_pending_paint(WINDOW_DOOMED),
            "[precondition] the marked window owes a paint"
        );
        assert!(
            SignalRuntime::has_pending(),
            "[precondition] the NextWake gate is up while a paint is owed"
        );

        // …and is closed before it ever draws. `WidgetApp::on_window_close`
        // scrubs its attribution (a dead window never runs `flush_for`).
        SignalRuntime::forget_owner(WINDOW_DOOMED);

        assert!(
            !SignalRuntime::owner_has_pending_paint(WINDOW_DOOMED),
            "the scrub must drop the destroyed window's owed paint"
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(WINDOW_LIVE),
            "no other window may inherit the scrubbed window's owed paint"
        );

        // THE LOAD-BEARING ASSERTIONS.
        assert!(
            !SignalRuntime::has_pending_paint(),
            "LOCKSTEP (no busy-spin): `forget_owner` removed the \
             LAST entry of PENDING_PAINT_OWNERS, yet the global \
             `Graph::pending_paint` flag is still UP. That is precisely the \
             state `flush_for`'s own source comment says must NEVER occur — \
             `pending_paint == true` over an empty owner set with a cleared \
             broadcast bit. The scrub must lower the flag with the last owner \
             (or derive the flag from the set), exactly as `flush_for` does \
             when its own removal empties the set."
        );
        assert!(
            !SignalRuntime::has_pending(),
            "LOCKSTEP (no busy-spin), via the ACTUAL NextWake gate: \
             `has_pending()` is what `about_to_wait` reads to schedule \
             `NextWake::Soon`, and `owner_has_pending_paint` is what \
             `window_needs_redraw` reads to decide whether to draw. With the \
             owner set empty every window answers `false`, so no window \
             draws, so no `flush_for` runs, so the flag never falls — the loop \
             wakes forever serving nobody. The scrub must leave the two in \
             lockstep."
        );

        // And the state must be genuinely quiescent, not merely reported so:
        // a redundant flush changes nothing.
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "post-condition: the graph is quiescent after the scrub"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Arm 2 — OVER-REACH GUARD. A surviving owner keeps the gate UP.
// ════════════════════════════════════════════════════════════════════════

/// Forbids the band-aid "clear the global flag unconditionally in the
/// scrub". Scrubbing ONE of two owners must leave the other's owed paint
/// both attributed AND scheduled — else the surviving window's frame is
/// silently lost (the opposite skew, equally forbidden).
#[test]
fn forget_of_one_owner_keeps_the_gate_up_for_the_survivor() {
    on_main(|| {
        SignalRuntime::flush();

        SignalRuntime::mark_pending_paint_for(WINDOW_DOOMED);
        SignalRuntime::mark_pending_paint_for(WINDOW_LIVE);
        assert!(
            SignalRuntime::owner_has_pending_paint(WINDOW_DOOMED)
                && SignalRuntime::owner_has_pending_paint(WINDOW_LIVE),
            "[precondition] both windows owe a paint"
        );

        // A scrub of a window that owes NOTHING must change nothing at all.
        SignalRuntime::forget_owner(WINDOW_BYSTANDER);
        assert!(
            SignalRuntime::has_pending(),
            "NO OVER-REACH: scrubbing a window that owes no paint must not \
             lower the gate while two other windows still owe one"
        );

        SignalRuntime::forget_owner(WINDOW_DOOMED);

        assert!(
            !SignalRuntime::owner_has_pending_paint(WINDOW_DOOMED),
            "the scrubbed window no longer owes a paint"
        );
        assert!(
            SignalRuntime::owner_has_pending_paint(WINDOW_LIVE),
            "NO OVER-REACH: the SURVIVING window still owes its paint — the \
             scrub is per-owner, exactly like `flush_for`"
        );
        assert!(
            SignalRuntime::has_pending_paint(),
            "NO OVER-REACH (lockstep, the other direction): a mark owed to a \
             surviving window MUST keep the global flag up. Clearing it here \
             would park the loop at `Idle` while a window still owes a frame \
             — a LOST frame instead of the busy-spin the opposite skew causes."
        );
        assert!(
            SignalRuntime::has_pending(),
            "NO OVER-REACH: the NextWake gate stays up for the survivor"
        );

        // Scrubbing the survivor too now empties the set — gate falls.
        SignalRuntime::forget_owner(WINDOW_LIVE);
        assert!(
            !SignalRuntime::has_pending(),
            "LOCKSTEP: with the last owner scrubbed the gate falls"
        );

        SignalRuntime::flush();
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Arm 3 — OVER-REACH GUARD. An outstanding BROADCAST keeps the gate UP.
// ════════════════════════════════════════════════════════════════════════

/// A wake-all broadcast is owed by EVERY window and is not per-owner, so
/// emptying the attributed owner set must NOT lower the gate while the
/// broadcast bit is still raised — `owner_has_pending_paint` answers `true`
/// for every window through that bit, so a window WILL draw and drain it.
#[test]
fn forget_of_the_last_owner_respects_an_outstanding_broadcast() {
    on_main(|| {
        SignalRuntime::flush();

        SignalRuntime::mark_pending_paint_broadcast();
        SignalRuntime::mark_pending_paint_for(WINDOW_DOOMED);
        assert!(
            SignalRuntime::has_pending(),
            "[precondition] a broadcast plus an attributed mark are owed"
        );

        SignalRuntime::forget_owner(WINDOW_DOOMED);

        assert!(
            SignalRuntime::owner_has_pending_paint(WINDOW_BYSTANDER),
            "the wake-all broadcast still makes EVERY window owe a paint — \
             the per-owner scrub cannot consume it"
        );
        assert!(
            SignalRuntime::has_pending_paint(),
            "NO OVER-REACH: emptying PENDING_PAINT_OWNERS must NOT lower the \
             global flag while the broadcast bit is still raised — some \
             window still owes a paint and will draw to drain it. Lowering it \
             here would drop a wake-all on the floor."
        );
        assert!(
            SignalRuntime::has_pending(),
            "NO OVER-REACH: the NextWake gate stays up for the broadcast"
        );

        // The broadcast is consumed by a flush (it is not per-owner), and
        // THEN everything is down together.
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::owner_has_pending_paint(WINDOW_BYSTANDER),
            "a flush consumes the broadcast bit"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "LOCKSTEP: broadcast bit and global flag clear together"
        );
    });
}
