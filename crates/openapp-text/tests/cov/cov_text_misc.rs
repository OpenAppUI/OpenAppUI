//! **Coverage probe — pure-logic long tail across openapp-text modules.**
//!
//! Fills uncovered lines/behaviors that the existing probe + unit suites
//! leave dark. Each test has a STRONG oracle (a concrete expected
//! value/relationship that would FAIL if the behavior regressed); none is
//! an assertion-free smoke. Shaping-dependent tests carry the standard
//! font-availability guard (skip — not fail — on a fontless host where the
//! control shapes to zero width).
//!
//! Targeted uncovered regions:
//!   - grapheme.rs 38/50/54-55/73/81-84: boundary-walk endpoints across
//!     multibyte + combining-mark + ZWJ-emoji clusters, plus the
//!     debug_assert out-of-range PANIC CONTRACTS.
//!   - edit_history.rs 246/314/323/392/432/488/514/576: the IME
//!     composition-then-external-replace-then-commit path (the previously
//!     CJK-panicking flow) + the `composition_replace_external` skip arm +
//!     nested-transaction outermost-commit promotion.
//!   - gap_buffer.rs `replace` / `set_composition`: the out-of-band
//!     replace clamps a stale composition marker, and a first-call range
//!     out of bounds or mid-codepoint collapses to its snapped start
//!     (the defensive arm), with version monotonicity + content
//!     correctness.
//!   - layout.rs 255-257/306/311/321-322/336/417/428/445:
//!     measure_intrinsic_max_width trailing-whitespace trim + the
//!     centiweight / font-style / align discriminant non-default arms
//!     (Bold / Italic / Center / End / Justify).
//!   - error.rs 49: the `ImeInvalidState` Display arm.

use openapp_paint::{Color, Paragraph};
use openapp_text::{
    next_boundary, prev_boundary, BytePos, CaretPos, EditHistory, FontStyle, FontWeight, TextAlign,
    TextError, TextLayoutEngine, TextModel, TextStyle, UndoableTextModel,
};

// =========================================================================
// grapheme.rs — boundary walking edge cases + panic contracts
// =========================================================================

/// Endpoints collapse correctly for the empty string (grapheme.rs:40-41,
/// 75-76 endpoint short-circuits and the 0-len cursor path).
#[test]
fn grapheme_empty_string_endpoints_are_zero() {
    assert_eq!(next_boundary("", 0), 0);
    assert_eq!(prev_boundary("", 0), 0);
}

/// `prev_boundary(text, text.len())` returns the start of the FINAL
/// cluster (rustdoc §"Behavior at endpoints"), exercising the
/// `Ok(Some(b))` arm (grapheme.rs:49) for a multibyte trailing cluster.
#[test]
fn grapheme_prev_from_end_lands_on_final_cluster_start_multibyte() {
    // "ab" + "é" (U+00E9, 2 UTF-8 bytes) = 4 bytes; final cluster starts
    // at byte 2.
    let s = "ab\u{00E9}";
    assert_eq!(s.len(), 4);
    assert_eq!(prev_boundary(s, s.len()), 2);
    // Round-trip identity (ARCH §9.1): prev(next(p)) == p for boundary p.
    assert_eq!(prev_boundary(s, next_boundary(s, 2)), 2);
}

/// A combining-mark cluster ("e" + U+0301) walks as ONE cluster: next from
/// 0 jumps the whole 3 bytes; prev from end returns to 0
/// (grapheme.rs:48-49 `Ok(Some)` + 79-80).
#[test]
fn grapheme_combining_mark_walks_as_single_cluster() {
    let s = "e\u{0301}"; // 3 bytes, 1 grapheme
    assert_eq!(s.len(), 3);
    assert_eq!(next_boundary(s, 0), 3);
    assert_eq!(prev_boundary(s, 3), 0);
}

/// A ZWJ emoji family is ONE cluster (25 bytes); next from 0 jumps to the
/// end, prev from the end returns to 0. Mid-cluster `pos` snaps forward to
/// the cluster end (grapheme.rs:64 doc + 79-80).
#[test]
fn grapheme_zwj_family_is_single_cluster_and_mid_snaps_to_end() {
    let s = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
    assert_eq!(s.len(), 25);
    assert_eq!(next_boundary(s, 0), s.len());
    assert_eq!(prev_boundary(s, s.len()), 0);
    // A position strictly inside the cluster (byte 4 — start of the ZWJ)
    // snaps forward to the cluster end (the whole family).
    assert_eq!(next_boundary(s, 4), s.len());
}

/// next_boundary on a position already AT a boundary returns the NEXT
/// boundary (step-forward semantics) for a multi-cluster string.
#[test]
fn grapheme_next_on_boundary_steps_to_following_cluster() {
    let s = "abc";
    assert_eq!(next_boundary(s, 0), 1);
    assert_eq!(next_boundary(s, 1), 2);
    assert_eq!(next_boundary(s, 2), 3);
    assert_eq!(next_boundary(s, 3), 3); // at end: stays
}

/// PANIC CONTRACT: `next_boundary` debug_asserts `pos <= text.len()`
/// (grapheme.rs:69-74). An out-of-range index fires the assert in debug.
#[test]
#[should_panic(expected = "next_boundary: pos")]
fn grapheme_next_boundary_out_of_range_panics() {
    let s = "abc"; // len 3
    let _ = next_boundary(s, 99);
}

/// PANIC CONTRACT: `prev_boundary` debug_asserts `pos <= text.len()`
/// (grapheme.rs:34-39).
#[test]
#[should_panic(expected = "prev_boundary: pos")]
fn grapheme_prev_boundary_out_of_range_panics() {
    let s = "abc"; // len 3
    let _ = prev_boundary(s, 99);
}

// =========================================================================
// edit_history.rs — the IME composition path (AUDIT GAP)
// =========================================================================

/// The previously-CJK-panicking flow: set_composition (insert preedit
/// "ni") → `replace` DURING active composition (the dispatcher's
/// `ime_replace` swapping the 2-byte preedit "ni" for the 3-byte commit
/// "你") → commit_composition. This drives:
///   - edit_history.rs:391-392 — `replace` sets composition_replace_external
///     because composition_range().is_some().
///   - edit_history.rs:246 — the implicit-transaction push for that replace.
///   - edit_history.rs:467 — commit_composition reads+clears the flag.
///   - edit_history.rs:514 — the `replace_was_external` skip (no duplicate
///     edit pushed) so no panic on the now-stale composition_range marker.
/// Oracle: no panic; correct final content "he你llo"; the external replace
/// records exactly ONE transaction; commit pushes NO second edit; and a
/// single undo restores the pre-composition text "hello". Provisional preedit
/// is not an undo destination; the commit records the original selection.
#[test]
fn edit_history_ime_replace_during_composition_commits_without_double_push() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("hello"));

    // Composition begins at an empty range (byte 2) with the 2-byte
    // preedit "ni" → "henillo". The in-flight preedit is NOT undoable.
    h.set_composition(2..2, "ni");
    assert_eq!(h.inner(), "henillo");
    assert_eq!(h.composition_range(), Some(2..4));
    assert_eq!(h.undo_depth(), 0);

    // The IME dispatcher's `ime_replace`: replace the 2-byte preedit "ni"
    // (bytes 2..4) with the 3-byte commit text "你" WHILE the composition
    // is still active. This sets `composition_replace_external` and pushes
    // exactly one implicit single-edit transaction.
    h.replace(BytePos(2)..BytePos(4), "\u{4F60}").unwrap();
    assert_eq!(h.inner(), "he\u{4F60}llo");
    assert_eq!(
        h.undo_depth(),
        1,
        "the external replace pushed exactly one transaction"
    );

    // Commit: must NOT panic on the now-stale (2-byte) composition marker
    // vs the new 3-byte content, and must NOT push a second (duplicate)
    // edit (the `replace_was_external` skip at edit_history.rs:514).
    h.commit_composition();
    assert_eq!(h.composition_range(), None);
    assert_eq!(
        h.undo_depth(),
        1,
        "commit_composition skipped the duplicate push (replace_was_external)"
    );

    // A single undo reverts the commit to the pre-composition text, without
    // resurrecting provisional preedit. Redo restores the committed character.
    assert!(h.undo().is_some());
    assert_eq!(
        h.inner(),
        "hello",
        "one undo restores the pre-composition text"
    );
    assert_eq!(h.undo_depth(), 0);
    assert!(h.redo().is_some());
    assert_eq!(h.inner(), "he你llo");
}

/// Pure set_composition → commit (no intervening external replace) takes
/// the OTHER arm at edit_history.rs:468-513 (`!replace_was_external`): the
/// commit-time edit IS pushed. Oracle: exactly one undoable transaction
/// after commit, and undo restores the pre-composition text.
#[test]
fn edit_history_pure_composition_commit_pushes_edit_and_undo_restores() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    h.set_composition(2..2, "ni");
    assert_eq!(h.inner(), "henillo");
    assert_eq!(h.undo_depth(), 0);

    h.commit_composition();
    assert_eq!(
        h.undo_depth(),
        1,
        "pure-set_composition commit pushes one transaction"
    );
    assert!(h.undo().is_some());
    assert_eq!(h.inner(), "hello");
}

/// `replace` with an out-of-bounds range hits the eager-validation arm
/// (edit_history.rs:372-374): Err, no mutation, no transaction recorded.
#[test]
fn edit_history_replace_out_of_bounds_errors_without_recording() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    let r = h.replace(BytePos(0)..BytePos(100), "X");
    assert_eq!(r, Err(TextError::InvalidByteRange));
    assert_eq!(h.undo_depth(), 0);
    assert_eq!(h.inner(), "hello");
}

/// Nested transactions: the innermost commit is a no-op; the OUTERMOST
/// commit promotes a non-empty open_txn to the undo stack
/// (edit_history.rs:569-576). Oracle: depth 0 after innermost commit, 1
/// after outermost, and ONE undo reverts both edits.
#[test]
fn edit_history_nested_transaction_promotes_on_outermost_commit() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    h.begin_transaction();
    h.begin_transaction();
    h.replace(BytePos(0)..BytePos(1), "H").unwrap();
    h.replace(BytePos(1)..BytePos(2), "E").unwrap();
    h.commit_transaction(); // innermost — no-op
    assert_eq!(h.undo_depth(), 0, "not promoted until outermost commit");
    h.commit_transaction(); // outermost — promotes (edit_history.rs:573)
    assert_eq!(h.undo_depth(), 1);
    assert_eq!(h.inner(), "HEllo");
    assert!(h.undo().is_some());
    assert_eq!(h.inner(), "hello", "one undo reverts the whole transaction");
}

// =========================================================================
// gap_buffer.rs — a stale composition marker after a shrinking replace, and
// the defensive collapse of an unusable first-call range
// =========================================================================

/// An external `replace` SHRINKS the content out from under an active
/// composition marker: `replace` clamps the marker to the new length
/// (1..5 → 1..1), and the second `set_composition` replaces THAT range
/// (the second-call rule), inserting rather than slicing mid-content.
/// Oracle: exact content and marker at every step, and the version counter
/// strictly monotonic across every mutation.
#[test]
fn stale_composition_marker_clamps_on_replace_and_the_second_set_inserts_there() {
    let mut s = openapp_text::GapBuffer::from("hello");
    let v0 = <openapp_text::GapBuffer as TextModel>::version(&s);

    // First composition marks bytes 1..5 ("ello") then replaces them with
    // the 4-byte preedit "WXYZ": "h" + "WXYZ" = "hWXYZ". Marker = 1..5.
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 1..5, "WXYZ");
    assert_eq!(s, "hWXYZ");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(1..5)
    );
    let v1 = <openapp_text::GapBuffer as TextModel>::version(&s);
    assert!(v1 > v0, "set_composition bumps version: {v0} -> {v1}");

    // External replace SHRINKS the whole buffer to a single byte; the
    // marker (1..5) is clamped to the new length: 1..1.
    <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(5), "Z").unwrap();
    assert_eq!(s, "Z");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(1..1)
    );
    let v2 = <openapp_text::GapBuffer as TextModel>::version(&s);
    assert!(v2 > v1, "replace bumps version: {v1} -> {v2}");

    // Second set_composition replaces the clamped marker 1..1 (not the
    // caller's 0..0): "q" lands at the buffer end.
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 0..0, "q");
    assert_eq!(
        s, "Zq",
        "the second set inserts at the clamped marker, not a panic"
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(1..2)
    );
    let v3 = <openapp_text::GapBuffer as TextModel>::version(&s);
    assert!(
        v3 > v2,
        "version is strictly monotonic across the clamped second set: {v2} -> {v3}"
    );
}

/// The defensive arm of `set_composition`: with no active marker, a caller
/// range that is out of bounds, or that starts mid-codepoint, collapses to
/// an empty range at its start clamped and snapped down to a char boundary;
/// the preedit is inserted there and marked.
#[test]
fn an_unusable_first_call_range_collapses_to_its_snapped_start() {
    // Out of bounds: 1..9 on "ab" (len 2) → 1..1.
    let mut s = openapp_text::GapBuffer::from("ab");
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 1..9, "x");
    assert_eq!(s, "axb");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(1..2)
    );

    // Mid-codepoint: 1..1 inside "é" (bytes 0..2) → 0..0.
    let mut s = openapp_text::GapBuffer::from("\u{00E9}z");
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 1..1, "y");
    assert_eq!(s, "y\u{00E9}z");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(0..1)
    );
}

// =========================================================================
// layout.rs:255-257 — measure_intrinsic_max_width trailing-whitespace trim
// =========================================================================

/// `measure_intrinsic_max_width` TRIMS the trailing-whitespace run
/// (layout.rs:247-250): "word   " (three trailing spaces) measures the
/// SAME max width as "word" (the trailing spaces carry no max-content
/// advance), while INTERIOR spaces are preserved ("a b" wider than "ab").
/// Font-availability guard: skip if the control shapes to zero width.
#[test]
fn layout_measure_max_width_trims_trailing_whitespace_keeps_interior() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));

    let bare = engine.measure_intrinsic_max_width("word", &style);
    if bare == 0.0 {
        eprintln!(
            "skipping max-width trim probe: host produced zero-width shaping \
             (no system font available)"
        );
        return;
    }

    let trailing = engine.measure_intrinsic_max_width("word   ", &style);
    // Trailing whitespace is stripped before shaping → identical width.
    assert!(
        (trailing - bare).abs() < 0.01,
        "trailing whitespace must be trimmed: bare={bare}, trailing={trailing}"
    );

    // Anti-vacuity: interior space carries real advance, so "a b" is
    // strictly wider than "ab".
    let with_interior = engine.measure_intrinsic_max_width("a b", &style);
    let without_interior = engine.measure_intrinsic_max_width("ab", &style);
    assert!(
        with_interior > without_interior + 0.5,
        "interior space must widen max width: 'a b'={with_interior} vs 'ab'={without_interior}"
    );
}

// =========================================================================
// layout.rs discriminant non-default arms (306/311/321-322/336/417/428/445)
// =========================================================================

/// Non-Regular weight + Italic style + a non-decoration both thread through
/// `build_skia_paragraph` (weight map at 296-307, slant at 308-312,
/// decoration at 319-323) AND stamp the non-default cache-key discriminants
/// (via `FontWeight::centiweight` / `FontStyle::discriminant`). Oracle:
/// Bold shapes STRICTLY WIDER than plain Regular (heavier stems widen
/// advances), and Bold+Italic+Underline shapes differently from Bold (a real
/// italic face). Font-availability guarded.
#[test]
fn layout_bold_italic_underline_shapes_wider_than_plain_regular() {
    let engine = TextLayoutEngine::new();

    let mut regular = TextStyle::plain(32.0, Color::rgb(0, 0, 0));
    regular.weight = FontWeight::Regular;
    regular.style = FontStyle::Normal;

    let mut heavy = regular.clone();
    heavy.weight = FontWeight::Bold;
    heavy.style = FontStyle::Italic;
    heavy.decoration = openapp_text::TextDecoration::Underline;

    let text = "Hamburgefonstiv";
    let regular_width = engine
        .layout(
            text,
            &regular,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    let heavy_width = engine
        .layout(
            text,
            &heavy,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;

    if regular_width == 0.0 {
        eprintln!(
            "skipping bold/italic width probe: host produced zero-width \
             shaping (no system font available)"
        );
        return;
    }

    assert!(
        heavy_width > 0.0,
        "Bold+Italic width must be positive, got {heavy_width}"
    );
    // Each flag must reach the shaper as its own face. The widths are NOT
    // ordered Bold+Italic > Regular in general: that holds for SF but not for
    // the bundled Noto (its italic is narrow enough that Bold Italic comes out
    // a hair narrower than Regular), so the weight and the slant are pinned
    // separately.
    let mut bold = regular.clone();
    bold.weight = FontWeight::Bold;
    let bold_width = engine
        .layout(
            text,
            &bold,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    assert!(
        bold_width > regular_width + 2.0,
        "Bold ({bold_width}) must shape strictly wider than plain Regular \
         ({regular_width}) by a real margin"
    );
    assert!(
        (heavy_width - bold_width).abs() > 2.0,
        "Bold+Italic+Underline ({heavy_width}) must shape against an italic face, \
         not Bold's ({bold_width})"
    );
}

/// The align discriminant non-default arms (align_to_discriminant
/// Center:443 / End:444 / Justify:445) all flow through layout() without
/// panic and produce a finite, positive intrinsic width. Oracle: every
/// non-Start alignment shapes the same glyph string to the SAME positive
/// intrinsic width (alignment shifts glyph X within the line but does not
/// change the natural single-line max-intrinsic advance). Font-guarded.
#[test]
fn layout_all_alignments_produce_finite_positive_width() {
    let engine = TextLayoutEngine::new();
    let text = "alpha beta gamma";

    let mut start = TextStyle::plain(20.0, Color::rgb(0, 0, 0));
    start.align = TextAlign::Start;
    let start_width = engine
        .layout(
            text,
            &start,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;

    if start_width == 0.0 {
        eprintln!(
            "skipping alignment width probe: host produced zero-width shaping \
             (no system font available)"
        );
        return;
    }

    for align in [TextAlign::Center, TextAlign::End, TextAlign::Justify] {
        let mut style = start.clone();
        style.align = align;
        let w = engine
            .layout(
                text,
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .width;
        assert!(
            w.is_finite() && w > 0.0,
            "alignment {align:?} must yield a finite positive width, got {w}"
        );
        // Natural single-line max-intrinsic width is alignment-invariant.
        assert!(
            (w - start_width).abs() < 0.01,
            "alignment {align:?} width {w} must match Start width {start_width} \
             (alignment shifts X within the line, not the intrinsic advance)"
        );
    }
}

// =========================================================================
// error.rs:49 — ImeInvalidState Display arm
// =========================================================================

/// `TextError::ImeInvalidState`'s Display arm (error.rs:49) renders the
/// canonical "IME composition state mismatch" message, distinct from the
/// `InvalidByteRange` arm. Also exercises the derived Debug.
#[test]
fn error_ime_invalid_state_display_and_debug() {
    let e = TextError::ImeInvalidState;
    assert_eq!(format!("{e}"), "IME composition state mismatch");
    // Debug derive prints the variant name.
    assert_eq!(format!("{e:?}"), "ImeInvalidState");
    // Distinct from the other arm's Display.
    assert_ne!(
        format!("{}", TextError::ImeInvalidState),
        format!("{}", TextError::InvalidByteRange)
    );
    // std::error::Error is implemented (error.rs:54).
    let _as_err: &dyn std::error::Error = &e;
}

// CaretPos/UndoableTextModel imported to drive the public undo surface
// above; reference the type so the import is never flagged unused if a
// future refactor drops a use site.
const _: fn() = || {
    let _ = CaretPos(0);
    fn _needs_undoable<M: UndoableTextModel>() {}
};
