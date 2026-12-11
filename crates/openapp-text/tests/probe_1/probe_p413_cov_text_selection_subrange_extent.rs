//! P4.13 COVERAGE PROBE [text/measure] — a single-line INTERIOR sub-range
//! selection produces a rect set whose x-extent COVERS the selected glyphs and
//! is STRICTLY NARROWER than the full-line selection, and whose left edge sits
//! at-or-after the start-byte caret.
//!
//! POSITIVE-PATH / CORRECTNESS focus: prove the selection highlight TRACKS THE
//! ACTUAL BYTE RANGE, not the whole line. For "abcdefghij" shaped at INFINITY
//! (one line), selecting the interior bytes 2..5 ("cde") must:
//!   (a) produce at least one rect (the selection is non-empty);
//!   (b) have a total width STRICTLY LESS THAN the full-line selection 0..len
//!       (a proper sub-extent — 3 glyphs of ink, not all 10); and
//!   (c) begin at-or-after the caret for byte 2 (the selection starts where the
//!       selected range starts, within an epsilon for box vs. caret rounding).
//!
//! SEAM: `crates/openapp-text/src/paragraph.rs:429`
//!   `LaidOutParagraph::selection_rects(range)` → Skia
//!   `get_rects_for_range(start..end, Tight, Tight)`.
//!
//! ASSERT (meaningful correctness, band-aid-immune):
//!   * `full = selection_rects(0..len)`  has STRICTLY POSITIVE total width
//!     (else the host font is zero-advance — skip, do not vacuously pass).
//!   * `sub  = selection_rects(2..5)`    is NON-EMPTY.
//!   * Σ widths(sub) < Σ widths(full)    — the interior selection is a PROPER
//!     sub-extent. Would FAIL if `selection_rects` ignored the byte range and
//!     always highlighted the whole line, or collapsed every range to the same
//!     boxes.
//!   * leftmost-x(sub) >= caret_rect(BytePos(2)).origin.x − eps — the highlight
//!     begins at/after the start-byte caret (it is POSITIONED at the range, not
//!     pinned to the line origin). Cross-checks the rect API against the caret
//!     API at the same byte.
//!
//! EXPECTED (correct behavior): GREEN — the interior selection is a properly
//! positioned, strictly-narrower sub-extent of the full-line selection. If the
//! sub-range selection is as wide as (or wider than) the full line, or begins
//! left of the byte-2 caret, that is a RED witness of a NEW bug beyond the known
//! set (selection geometry not tracking the byte range). Do NOT fix / weaken /
//! ignore.
//!
//! EXISTING (do not duplicate):
//!   * `text_layout_engine.rs::selection_rects_spans_multiple_lines` exercises
//!     ONLY the FULL range `0..text.len()` and asserts `count >= line_count`
//!     plus per-rect non-negative dims — it never selects a PARTIAL range, and
//!     so can make no claim about a sub-extent's WIDTH or POSITION relative to
//!     the full line or to a caret. This probe is the partial-range complement.
//!
//! Selection geometry is produced only by the Skia textlayout path, a
//! hard dependency of the crate.
//!
//! CI-host guard: a zero-advance host font collapses every rect to zero width
//! (no real shaping). With zero full-line width there is no sub-extent to
//! compare, so the probe skips. This does NOT mask a real RED: a genuine
//! whole-line-highlight regression with real glyphs still yields full width > 0
//! and trips the strict-narrower check below.

type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_paint::Color;
use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

/// Pure-ASCII run: 10 single-byte graphemes, so byte offsets 0,2,5,len are all
/// valid grapheme boundaries and 2..5 is a clean interior range ("cde").
const TEXT: &str = "abcdefghij";

fn total_width(rects: &[Rect]) -> f32 {
    rects.iter().map(|r| r.size.width).sum()
}

#[test]
fn interior_selection_is_a_strictly_narrower_positioned_subextent_of_the_full_line() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));

    // INFINITY width => no wrapping => a single line. Guard the assumption so a
    // multi-line shaping (which would break the single-line extent comparison
    // by design) is reported, not silently accepted.
    let para = engine.layout(
        TEXT,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        para.line_count(),
        1,
        "internal: '{TEXT}' at INFINITY width must be a SINGLE line for the \
         sub-extent comparison to be meaningful; got {} lines",
        para.line_count()
    );

    let len = TEXT.len();

    let full = para.selection_rects(0..len);
    let sub = para.selection_rects(2..5);

    let full_w = total_width(&full);

    // Zero-advance CI font: nothing to compare. Skip rather than assert a
    // vacuous truth. A real whole-line regression with real glyphs still has
    // full_w > 0 and reaches the strict-narrower assertion.
    if full_w <= 0.0 {
        eprintln!(
            "skip: host font produced zero full-line selection width for \
             '{TEXT}' (full rects = {full:?}); no sub-extent to compare."
        );
        return;
    }

    // --- (a) sub-range selection is NON-EMPTY: an interior range produces ink.
    assert!(
        !sub.is_empty(),
        "selection_rects(2..5) returned NO rects for a non-empty interior range \
         on a shaped single line; full-line selection had {} rects (total width \
         {full_w}). The selection geometry produced nothing for the byte range.",
        full.len()
    );

    let sub_w = total_width(&sub);

    // --- (b) STRICTLY NARROWER: the interior 3-glyph selection covers less x
    // than the full 10-glyph line. The core correctness claim — selection
    // tracks the byte range, not the whole line. ---
    assert!(
        sub_w < full_w,
        "interior selection_rects(2..5) total width ({sub_w}) is NOT strictly \
         less than the full-line selection_rects(0..{len}) total width \
         ({full_w}). The sub-range highlight is as wide as (or wider than) the \
         whole line — selection geometry is NOT tracking the byte range. \
         sub = {sub:?}; full = {full:?}",
    );

    // Sanity: the interior selection must itself have positive width (it is real
    // ink, not an empty box). This rules out a degenerate non-empty-but-zero set.
    assert!(
        sub_w > 0.0,
        "interior selection_rects(2..5) is non-empty but has zero total width \
         ({sub_w}); expected the 3-glyph range 'cde' to cover positive x. \
         sub = {sub:?}"
    );

    // --- (c) POSITIONED at the range start: the leftmost selection box begins
    // at-or-after the caret for byte 2. The selection is anchored to the byte
    // range, not pinned to the line origin. eps absorbs box-vs-caret rounding
    // and Tight-rect vs leading-edge differences. ---
    let sub_left = sub.iter().map(|r| r.origin.x).fold(f32::INFINITY, f32::min);
    let caret2_x = para.caret_rect(BytePos(2)).origin.x;
    let eps = 1.0_f32;
    assert!(
        sub_left >= caret2_x - eps,
        "interior selection's leftmost x ({sub_left}) is LEFT OF the byte-2 \
         caret x ({caret2_x}) beyond eps ({eps}). The selection begins before \
         its start byte — it is not positioned at the selected range. \
         sub = {sub:?}"
    );
}
