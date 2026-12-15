//! COVERAGE witnesses — IME/edit STRAGGLER lines in `openapp-text` the
//! campaign's curated named-target set never exercises. Band-aid-immune: every
//! assertion reads a real observable (the `EditHistory` inner buffer bytes / the
//! composition-range marker / the undo depth / the live caret Signal cell),
//! never a source string.
//!
//! ## `edit_history.rs:643` — the NO-SNAPSHOT `abort_composition` fallback.
//!
//! `EditHistory::abort_composition` restores the pre-composition buffer from the
//! [`PreCompositionSnapshot`] captured at `set_composition` time. But the
//! snapshot is captured ONLY for a WELL-FORMED initial range
//! (`range.start <= range.end && range.end <= len`). An untrusted IME can start
//! a composition with a MALFORMED range: the snapshot capture is skipped
//! (`pre_composition` stays `None`), yet the inner plain model still clamps
//! the range to a safe slot and marks a composition (`composition_range` becomes
//! `Some`). Aborting THAT composition takes the documented best-effort fallback
//! — `restore.as_deref().unwrap_or("")` with `restore == None` — dropping the
//! marked preedit WITHOUT recording an undoable edit. The existing abort
//! witnesses all start from a WELL-FORMED range (snapshot present), so the
//! `None` arm is never reached. Non-vacuity: the buffer carries the clamped
//! preedit and the marker is `Some` BEFORE the abort (so abort's `Some(range)`
//! body genuinely runs), and the abort returns the buffer to its pre-composition
//! bytes (a mutation of the `unwrap_or("")` literal to anything else would leave
//! those bytes behind).
//!
//! ## `caret.rs:658` — `Caret::position_signal()` exposes the LIVE backing cell.
//!
//! `position()` must hand back the SAME `ReadSignal<CaretPos>` the caret mutates
//! (the Phase 3.1 D1 BINDING), not a fresh `Signal::new(default)` — otherwise a
//! subscriber wired to the returned signal would never see caret motion. Pinned
//! by reading the returned cell AFTER a `set_position` on the caret. (Also
//! covered by `cov_caret_geometry` / `cov_caret_movement`, which lie outside the
//! campaign's curated target set.)
//!
//! ## DO NOT
//! Do NOT add `#[ignore]`, delete this file, or weaken/invert the assertions.

#![forbid(unsafe_code)]

use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{Caret, CaretPos, EditHistory, TextModel, UndoableTextModel};

// ════════════════════════════════════════════════════════════════════
// edit_history.rs:643 — the no-snapshot abort_composition fallback.
// (EditHistory<openapp_text::GapBuffer> is signals-runtime-free and the plain
// model owns its composition marker — so no on_main.)
// ════════════════════════════════════════════════════════════════════

/// A composition STARTED with a malformed initial range never captures a
/// pre-composition snapshot, so aborting it takes the `restore == None`
/// best-effort fallback (`unwrap_or("")`): drop the marked preedit, restore the
/// pre-composition bytes, record NOTHING undoable.
#[test]
fn abort_of_malformed_range_composition_takes_no_snapshot_fallback() {
    // "abc" (len 3). Start a composition with an OUT-OF-BOUNDS range
    // (end 20 > len 3): the snapshot capture is skipped (range.end > len), but
    // the inner GapBuffer clamps to an empty slot at min(10, 3) == 3 and
    // marks a live composition there.
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("abc"));
    h.set_composition(10..20, "X");

    // ── Preconditions (non-vacuity): the malformed start DID insert the preedit
    // AND mark a composition, so abort's `Some(range)` body runs — and it pushed
    // NOTHING onto the undo stack.
    assert_eq!(
        h.inner().to_string(),
        "abcX",
        "malformed-range set_composition clamps into a safe slot and inserts the preedit"
    );
    assert_eq!(
        h.composition_range(),
        Some(3..4),
        "an inner composition IS marked (so abort takes the Some(range) arm, not the no-op)"
    );
    assert_eq!(
        h.undo_depth(),
        0,
        "set_composition never pushes an undoable edit"
    );

    // ── ABORT. No snapshot was captured (the malformed range skipped it), so
    // `restore` is None → the `unwrap_or("")` fallback drops the preedit.
    h.abort_composition();

    assert_eq!(
        h.inner().to_string(),
        "abc",
        "[cov #643] a no-snapshot abort drops the preedit best-effort (restore \"\") — \
         the buffer returns to its pre-composition bytes"
    );
    assert_eq!(
        h.composition_range(),
        None,
        "[cov #643] the abort clears the composition marker"
    );
    assert_eq!(
        h.undo_depth(),
        0,
        "[cov #643] a cancel is NOT a user edit — nothing lands on the undo stack"
    );

    // ── Resurrection guard: with an empty undo stack, an undo is a no-op — the
    // dropped preedit can never come back as committed text.
    assert_eq!(
        h.undo(),
        None,
        "[cov #643] nothing to undo — the dropped preedit cannot resurrect"
    );
    assert_eq!(
        h.inner().to_string(),
        "abc",
        "[cov #643] the buffer stays 'abc' across the no-op undo"
    );
}

// ════════════════════════════════════════════════════════════════════
// caret.rs:658 — Caret::position_signal() returns the live mutation-backed cell.
// (Caret::new / set_position touch the main-thread-pinned signals runtime,
// so route through a singleton worker thread — mirrors cov_caret_geometry.)
// ════════════════════════════════════════════════════════════════════

/// Run `f` on the singleton worker thread; propagate panics back.
use openapp_test_worker::on_main;

/// `position()` must return the SAME Signal cell `set_position` writes — read
/// the returned cell AFTER a caret move and it reflects the new position. A stub
/// returning a fresh `Signal::new(default)` would stay at 0.
#[test]
fn caret_position_returns_the_live_backing_cell() {
    on_main(|| {
        let mut registry = TextModelRegistryImpl::new();
        let model: Box<dyn TextModel> =
            Box::new(openapp_text::GapBuffer::from("hello".to_string()));
        let id = registry.register(model);
        let caret = Caret::new(id);

        // Snapshot the returned cell BEFORE the move.
        let pos_cell = caret.position_signal();
        assert_eq!(
            pos_cell.peek(),
            CaretPos(0),
            "a fresh caret sits at position 0"
        );

        // Mutate the caret; the ALREADY-CAPTURED cell must observe it.
        caret.set_position(CaretPos(3));
        openapp_signals::SignalRuntime::settle_derived();
        assert_eq!(
            pos_cell.peek(),
            CaretPos(3),
            "[cov #658] position() exposes the LIVE cell set_position writes (D1 binding), \
             not a fresh Signal"
        );
    });
}
