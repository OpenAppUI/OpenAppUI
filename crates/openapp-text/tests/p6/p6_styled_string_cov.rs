//! p6-02 VERIFICATION-PHASE coverage + mutation-kill closure for the
//! framework-default [`StyledString`] model (Phase 6 airtight pass, WF-3).
//!
//! `p6_styled_string_behavior.rs` (the 3 shipped gates) + `p6_styled_string_harden.rs`
//! (the confirmed-bug regression witnesses + by-hand mutation drivers) already
//! cover the headline contract. This file CLOSES the residual coverage gaps the
//! `cargo llvm-cov --show-missing-lines` measurement surfaced AND adds the two
//! mutation-kills the existing suite MISSED (proven by applying the mutation and
//! observing the existing kill-test stay GREEN):
//!
//!   * `set_composition` END char-boundary check (`is_char_boundary(actual_range.end)`):
//!     the existing `mutkill_set_composition_mid_codepoint_snaps_no_panic` feeds a
//!     range whose START is already mid-codepoint, so the `&&`-conjunction short-
//!     circuits before the END check — dropping the END check SURVIVED. The new
//!     `setcomp_aligned_start_midcodepoint_end_snaps_no_panic` feeds an ALIGNED
//!     start + mid-codepoint end so the END check is load-bearing (mutant → panic).
//!
//!   * `set_style` empty-range guard (`if raw_end <= raw_start`): the existing
//!     `mutkill_set_style_empty_range_guard` uses an ASCII empty range where
//!     `grapheme_floor == grapheme_ceil`, so the downstream `before_runs == runs`
//!     no-op guard masks a `<=`→`<` mutation (it SURVIVED). A MID-CLUSTER empty
//!     range (`set_style(p..p)` with `p` inside é / a ZWJ family) makes the
//!     `<=` load-bearing: the `<` mutant falls through and `grapheme_floor(p)` /
//!     `grapheme_ceil(p)` straddle to the WHOLE cluster → a spurious restyle +
//!     version bump. `setstyle_empty_range_mid_*` kill it.
//!
//! Plus reachable-line coverage for: `Default::default`, the `TextModel` trait
//! boundary/version wrappers, `next_or_self_grapheme`'s aligned early-return,
//! the `TextModel::replace` mid-codepoint `Err`, `clamp_composition`'s c_start
//! snap-back loop, and the previously-UNTESTED `UndoableTextModel` transaction
//! seam (`begin_transaction`/`commit_transaction` — multi-run atomic-undo, the
//! mutation_plan's flagged paste-atomicity seam, exercised on the model directly
//! rather than only through `EditHistory`).
//!
//! # AP#15 / AP#18 doctrine
//! Every assertion reads a REAL observable — the post-op run LIST via `runs_in`,
//! literal text, a real `version()`, `composition_range()`, or a panic captured
//! via `catch_unwind`. NEVER a return-value/trace proxy. The dead-defensive
//! seams (`.max(prev_snapped)`, the normalize over/undershoot reconcile, and the
//! `set_style` snap-collapse / `restyle_range` `start>=end` early-returns) are
//! documented in `styled_string.rs` + the report, NOT fake-killed.
//!
//! # Registry
//! docs/build/phase6-RichText/INDEX.md

use openapp_text::{
    BytePos, CaretPos, RichStyle, StyledString, StyledTextModel, TextModel, UndoableTextModel,
};
use std::ops::Range;

// ─────────────────────────────────────────────────────────────────────────
// Helpers
// ─────────────────────────────────────────────────────────────────────────

fn run_list(m: &StyledString) -> Vec<(Range<usize>, RichStyle)> {
    m.runs_in(BytePos(0)..m.len())
        .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
        .collect()
}

fn bold() -> RichStyle {
    RichStyle::default().with_bold(true)
}
fn italic() -> RichStyle {
    RichStyle::default().with_italic(true)
}
fn under() -> RichStyle {
    RichStyle::default().with_underline(true)
}

/// The 4-cluster ZWJ family (man-woman-girl-boy), ONE grapheme cluster.
const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";

// ═════════════════════════════════════════════════════════════════════════
// NEW MUTATION-KILLS — seams that SURVIVED the existing suite
// ═════════════════════════════════════════════════════════════════════════

// ── set_composition END char-boundary check ────────────────────────────────
// Drives an ALIGNED start + a MID-codepoint end on the FIRST composition call
// (so `actual_range == range`, the only path where a caller-supplied range is
// not yet self-snapped). The correct code's `is_char_boundary(actual_range.end)`
// term sends it to the else-branch (snap to `start..start`); a mutant that drops
// that term takes the unsafe `actual_range` branch and `replace_range(3..4)` on
// "café" panics (byte 4 is mid-'é'). The existing mid-codepoint test fails the
// START check first, so it never exercises this term.
#[test]
fn setcomp_aligned_start_midcodepoint_end_snaps_no_panic() {
    // "café": c=0, a=1, f=2, é=3..5. range 3..4 — start=3 ALIGNED, end=4 mid-é.
    let mut m = StyledString::with_text("caf\u{00E9}", RichStyle::default());
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut mm = m.clone();
        mm.set_composition(3..4, "Q");
        (mm.as_str().to_string(), mm.composition_range())
    }));
    let (text, comp) = res.expect("set_composition with a mid-codepoint END must NOT panic");
    assert_eq!(
        text, "cafQ\u{00E9}",
        "the unsafe end is snapped → insert lands at byte 3 (before é)"
    );
    assert_eq!(
        comp,
        Some(3..4),
        "composition marks the inserted 'Q' at [3..4)"
    );
    let _ = &mut m;
}

// A second, harsher case: aligned start at byte 0, mid-codepoint end inside a
// CJK char, confirming the snap collapses to start..start (insert-at-start).
#[test]
fn setcomp_aligned_start_zero_midcodepoint_end_snaps_to_start() {
    // "你好": 你=0..3, 好=3..6. range 0..1 — start=0 aligned, end=1 mid-你.
    let mut m = StyledString::with_text("\u{4F60}\u{597D}", bold());
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut mm = m.clone();
        mm.set_composition(0..1, "A");
        mm.as_str().to_string()
    }));
    let text = res.expect("set_composition mid-codepoint end must NOT panic");
    assert_eq!(text, "A\u{4F60}\u{597D}", "snapped to insert at byte 0");
    let _ = &mut m;
}

// ── set_style empty-range guard `<=` (load-bearing at MID-CLUSTER) ──────────
// An empty `set_style(p..p)` where `p` falls INSIDE a grapheme cluster. The
// `raw_end <= raw_start` guard makes it a true no-op. A mutant `<` lets it fall
// through; then `grapheme_floor(p)` snaps back to the cluster START and
// `grapheme_ceil(p)` snaps forward to the cluster END, so the empty request
// spuriously restyles the WHOLE cluster (version bumps, run list splits). The
// existing ASCII-byte test cannot catch this (floor==ceil==p there).
#[test]
fn setstyle_empty_range_mid_precomposed_cluster_is_noop() {
    // "aéb": a=0..1, é=1..3, b=3..4. Empty range 2..2 (mid-é).
    let mut m = StyledString::with_text("a\u{00E9}b", RichStyle::default());
    let v0 = m.version();
    let before = run_list(&m);
    m.set_style(BytePos(2)..BytePos(2), bold());
    assert_eq!(
        m.version(),
        v0,
        "an empty-range set_style MID-cluster must be a true no-op (no version bump)"
    );
    assert_eq!(
        run_list(&m),
        before,
        "an empty-range set_style MID-cluster must NOT restyle the surrounding cluster"
    );
    assert_eq!(m.undo(), None, "no phantom undo entry recorded");
}

#[test]
fn setstyle_empty_range_mid_zwj_family_is_noop() {
    // "a<FAMILY>b": empty set_style at byte 5 (char-aligned but mid-family).
    let seed = format!("a{FAMILY}b");
    let mut m = StyledString::with_text(&seed, RichStyle::default());
    let v0 = m.version();
    let before = run_list(&m);
    m.set_style(BytePos(5)..BytePos(5), bold());
    assert_eq!(
        m.version(),
        v0,
        "empty-range set_style mid-ZWJ-family must NOT bump version"
    );
    assert_eq!(
        run_list(&m),
        before,
        "empty-range set_style mid-ZWJ-family must NOT split/restyle the family"
    );
    assert_eq!(m.undo(), None, "no phantom undo entry recorded");
}

// ═════════════════════════════════════════════════════════════════════════
// UndoableTextModel TRANSACTION coverage (begin/commit — multi-run atomic undo)
// The mutation_plan's flagged paste-atomicity seam, driven on the model directly.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn transaction_collapses_multi_run_paste_into_one_undo() {
    // A "paste" of three differently-styled runs inside ONE transaction reverts
    // with a SINGLE undo (text + runs to the pre-paste state).
    let mut m = StyledString::with_text("hi", bold());
    let before_text = m.as_str().to_string();
    let before_runs = run_list(&m);
    m.begin_transaction();
    m.replace_styled(BytePos(2)..BytePos(2), "AA", bold());
    m.replace_styled(BytePos(4)..BytePos(4), "BB", italic());
    m.replace_styled(BytePos(6)..BytePos(6), "CC", under());
    m.commit_transaction();
    assert_eq!(m.as_str(), "hiAABBCC");
    let pasted = run_list(&m);
    assert!(
        pasted.len() >= 3,
        "the multi-run paste produced >=3 runs: {pasted:?}"
    );
    // ONE undo reverts the WHOLE transaction.
    m.undo();
    assert_eq!(
        m.as_str(),
        before_text,
        "a single undo reverts the entire transaction"
    );
    assert_eq!(
        run_list(&m),
        before_runs,
        "the run list is restored to the pre-transaction state"
    );
    // A SECOND undo is a no-op (the transaction was the only undoable unit on a
    // fresh with_text seed).
    assert_eq!(m.undo(), None, "the transaction was exactly ONE undo step");
}

#[test]
fn transaction_redo_replays_whole_paste_and_returns_final_caret() {
    let mut m = StyledString::new();
    m.begin_transaction();
    m.replace_styled(BytePos(0)..BytePos(0), "ab", bold());
    m.replace_styled(BytePos(2)..BytePos(2), "cd", italic());
    m.commit_transaction();
    let after_text = m.as_str().to_string();
    let after_runs = run_list(&m);
    // undo returns the caret BEFORE the transaction (caret_before of the kept
    // floor snapshot = the first edit's start = CaretPos(0)).
    assert_eq!(m.undo(), Some(CaretPos(0)), "undo → pre-transaction caret");
    assert_eq!(m.as_str(), "");
    // redo replays the WHOLE transaction and returns the LAST edit's caret_after
    // (CaretPos(4) = end of "abcd"), per commit_transaction's carry-forward.
    assert_eq!(
        m.redo(),
        Some(CaretPos(4)),
        "redo → post-transaction caret (carried from the last edit)"
    );
    assert_eq!(m.as_str(), after_text);
    assert_eq!(run_list(&m), after_runs);
}

#[test]
fn nested_transaction_inner_commit_is_noop_outer_collapses() {
    let mut m = StyledString::new();
    m.begin_transaction();
    m.begin_transaction(); // nested → depth 2
    m.replace_styled(BytePos(0)..BytePos(0), "x", bold());
    m.replace_styled(BytePos(1)..BytePos(1), "y", italic());
    m.commit_transaction(); // INNER — must be a no-op for undo grouping
    assert_eq!(m.as_str(), "xy");
    // After the inner (no-op) commit, the two edits are NOT yet collapsed: an
    // undo here would only revert the LAST edit (the outer txn still open).
    m.commit_transaction(); // OUTER — collapse all into ONE step
    m.undo();
    assert_eq!(
        m.as_str(),
        "",
        "the OUTERMOST commit collapses the nested transaction into ONE undo step"
    );
    assert_eq!(m.undo(), None, "exactly one undo step for the whole nest");
}

#[test]
fn stray_commit_transaction_with_no_open_txn_is_noop() {
    // commit_transaction with txn_depth == 0 (defensive early-return).
    let mut m = StyledString::with_text("hi", bold());
    let v0 = m.version();
    m.commit_transaction();
    assert_eq!(
        m.version(),
        v0,
        "a stray commit with no open transaction must NOT bump version"
    );
    assert_eq!(m.undo(), None, "a stray commit records nothing");
    assert_eq!(m.as_str(), "hi");
}

#[test]
fn single_edit_transaction_is_one_undo_step() {
    // begin → ONE edit → commit: the floor+1 truncate branch is a no-op (only
    // one snapshot), so the edit stays a single undo step.
    let mut m = StyledString::with_text("ab", bold());
    m.begin_transaction();
    m.replace_styled(BytePos(2)..BytePos(2), "Z", italic());
    m.commit_transaction();
    assert_eq!(m.as_str(), "abZ");
    m.undo();
    assert_eq!(m.as_str(), "ab", "the single-edit transaction reverts");
    assert_eq!(m.undo(), None);
}

#[test]
fn empty_transaction_records_nothing() {
    // begin → (no edits) → commit: floor == undo_stack.len(), nothing to collapse.
    let mut m = StyledString::with_text("ab", bold());
    let v0 = m.version();
    m.begin_transaction();
    m.commit_transaction();
    assert_eq!(m.version(), v0, "an empty transaction bumps nothing");
    assert_eq!(m.undo(), None, "an empty transaction records no undo step");
}

// ═════════════════════════════════════════════════════════════════════════
// REACHABLE-LINE COVERAGE for the small uncovered seams
// ═════════════════════════════════════════════════════════════════════════

// `Default::default()` → `Self::new()`.
#[test]
fn default_constructs_empty_document() {
    let m: StyledString = StyledString::default();
    assert_eq!(m.len(), BytePos(0));
    assert!(
        run_list(&m).is_empty(),
        "Default::default() is the empty doc"
    );
    assert_eq!(*m.style_at(BytePos(0)), RichStyle::plain());
}

// `TextModel` trait wrappers: prev_boundary / next_boundary / version, driven
// THROUGH the trait so the wrapper bodies execute.
#[test]
fn textmodel_boundary_wrappers_round_trip_clusters() {
    // "a好": a=0..1, 好=1..4. next_boundary(0)=1, next_boundary(1)=4;
    // prev_boundary(4)=1, prev_boundary(1)=0.
    let m = StyledString::with_text("a\u{597D}", RichStyle::default());
    assert_eq!(
        <StyledString as TextModel>::next_boundary(&m, BytePos(0)),
        BytePos(1),
        "next_boundary past 'a'"
    );
    assert_eq!(
        <StyledString as TextModel>::next_boundary(&m, BytePos(1)),
        BytePos(4),
        "next_boundary past the CJK cluster"
    );
    assert_eq!(
        <StyledString as TextModel>::prev_boundary(&m, BytePos(4)),
        BytePos(1),
        "prev_boundary before the CJK cluster"
    );
    assert_eq!(
        <StyledString as TextModel>::prev_boundary(&m, BytePos(1)),
        BytePos(0),
        "prev_boundary before 'a'"
    );
}

#[test]
fn textmodel_version_wrapper_reflects_mutations() {
    let mut m = StyledString::new();
    let v0 = <StyledString as TextModel>::version(&m);
    m.replace_styled(BytePos(0)..BytePos(0), "x", bold());
    assert!(
        <StyledString as TextModel>::version(&m) > v0,
        "the TextModel::version wrapper reflects the mutation"
    );
}

// `next_or_self_grapheme`'s aligned-boundary early-return path: build a run
// boundary that lands EXACTLY on a grapheme boundary (so the snapper's `else if`
// arm finds `want == next_or_self_grapheme(want)` and keeps it without moving).
#[test]
fn run_boundary_on_grapheme_boundary_is_preserved_not_moved() {
    // Two ASCII runs split at byte 2 — already a grapheme boundary; the snapper
    // must keep the [0..2][2..4] partition exactly.
    let mut m = StyledString::new();
    m.replace_styled(BytePos(0)..BytePos(0), "ab", bold());
    m.replace_styled(BytePos(2)..BytePos(2), "cd", italic());
    assert_eq!(
        run_list(&m),
        vec![(0..2, bold()), (2..4, italic())],
        "a run boundary already on a grapheme boundary stays put"
    );
}

// `TextModel::replace` mid-codepoint endpoint → Err(InvalidByteRange).
#[test]
fn textmodel_replace_mid_codepoint_endpoint_is_err() {
    let mut m = StyledString::with_text("caf\u{00E9}", RichStyle::default()); // é = 3..5
    let r = <StyledString as TextModel>::replace(&mut m, BytePos(4)..BytePos(4), "X");
    assert_eq!(
        r,
        Err(openapp_text::TextError::InvalidByteRange),
        "a mid-codepoint replace endpoint is rejected"
    );
    assert_eq!(
        m.as_str(),
        "caf\u{00E9}",
        "the rejected replace left text intact"
    );
    // Also drive the start>end / end>len rejection branch.
    let r2 = <StyledString as TextModel>::replace(&mut m, BytePos(2)..BytePos(1), "X");
    assert_eq!(r2, Err(openapp_text::TextError::InvalidByteRange));
    let r3 = <StyledString as TextModel>::replace(&mut m, BytePos(0)..BytePos(99), "X");
    assert_eq!(r3, Err(openapp_text::TextError::InvalidByteRange));
}

// `clamp_composition` c_start snap-back loop: a shrinking edit that leaves the
// composition START straddling a multibyte char so the inner `while c_start ...`
// body executes (snaps c_start back to the cluster boundary).
#[test]
fn clamp_composition_snaps_start_back_off_a_multibyte_char() {
    // "好好好": each 好 is 3 bytes (0..3, 3..6, 6..9). Mark a composition over the
    // last two 好 (3..9). Then a TextModel::replace of the FIRST 好 (0..3) with a
    // 2-byte "AA" shifts everything left by 1 → text "AA好好" (A=0,1, 好=2..5,
    // 好=5..8). The stale comp marker 3..9 now has START=3 mid-好(2..5) and
    // END=9 past len(8): clamp snaps END→8 (boundary) and START→2 (off the 好),
    // exercising the c_start `while` body.
    let mut m = StyledString::with_text("\u{597D}\u{597D}\u{597D}", bold());
    m.set_composition(3..9, "\u{597D}\u{597D}"); // re-marks 3..9 (no length change)
    assert_eq!(m.composition_range(), Some(3..9));
    <StyledString as TextModel>::replace(&mut m, BytePos(0)..BytePos(3), "AA").unwrap();
    let comp = m.composition_range().expect("composition still present");
    // START snapped back off the multibyte char to byte 2 (a char boundary);
    // END snapped down to len (byte 8). Both endpoints char-aligned + in bounds.
    assert_eq!(comp, 2..8, "c_start snapped back to 2, c_end clamped to 8");
    assert!(
        m.as_str().is_char_boundary(comp.start) && m.as_str().is_char_boundary(comp.end),
        "both clamped endpoints are char-aligned"
    );
    // And the clamped range is sliceable (the live IME consumer path).
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        m.text_slice(BytePos(comp.start)..BytePos(comp.end))
            .into_owned()
    }));
    assert!(
        res.is_ok(),
        "the clamped composition range slices without panic"
    );
}
