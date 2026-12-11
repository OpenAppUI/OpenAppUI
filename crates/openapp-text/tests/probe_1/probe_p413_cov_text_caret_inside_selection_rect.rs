//! **Phase 4.13 coverage probe — TEXT / measure: the caret bar for a byte
//! offset INSIDE a selected range is geometrically ENCLOSED by that range's
//! selection rectangle (cross-helper consistency).**
//!
//! POSITIVE-PATH / CORRECTNESS probe (band-aid-immune, non-vacuous).
//!
//! ## What this proves
//! `caret_rect` and `selection_rects` share the same Skia backing
//! (`get_rects_for_range`), but no existing test ties their *geometry*
//! together. The contract that makes them consistent for a UI: if you
//! select bytes `1..6` of a single line and then place the caret on byte
//! `3` (an offset strictly inside that range), the thin caret bar must sit
//! INSIDE the highlighted selection rectangle — both its x and its y span.
//! A user clicking inside a highlight must land their caret on the
//! highlight, not beside or above/below it.
//!
//! For single-line `"abcdefgh"`:
//!   1. `selection_rects(1..6)` returns ≥ 1 rect (one visual line ⇒
//!      typically exactly one rect for a pure-LTR run);
//!   2. `caret_rect(BytePos(3))` is a zero-width bar at byte 3's leading
//!      edge;
//!   3. the caret's `origin.x` lies within `[sel.x, sel.x + sel.w]` (± eps)
//!      of SOME selection sub-rect, AND that same sub-rect vertically
//!      encloses the caret's y span (`[caret.y, caret.y + caret.h]` ⊆
//!      `[sel.y - eps, sel.y + sel.h + eps]`).
//!
//! ## Seam under test
//! `crates/openapp-text/src/paragraph.rs:335` `LaidOutParagraph::caret_rect`
//! (normal-case → Skia `get_rects_for_range(off..off+1, Tight, Tight)`,
//! `.first().rect.left/top/bottom`) vs `paragraph.rs:429`
//! `LaidOutParagraph::selection_rects` (Skia
//! `get_rects_for_range(start..end, Tight, Tight)` mapped to
//! `Rect{origin:(left,top), size:(right-left, bottom-top)}`). Both ride the
//! same `get_rects_for_range`; this is the first test asserting their
//! results are mutually CONSISTENT for an in-range offset.
//!
//! ## Why it is not a duplicate (DEDUP)
//!   * `probe_p413_cov_text_caret_x_monotone_within_ltr_line` sweeps only
//!     `caret_rect` x across offsets — it never reads `selection_rects` and
//!     never relates a caret to a selection highlight.
//!   * `probe_p413_cov_text_mixed_bidi_geometry` and
//!     `probe_p413_cov_text_rtl_caret_decreasing_x` read `selection_rects`
//!     only for *summed width* / direction sanity — neither cross-checks a
//!     caret against a selection rect's bounds.
//!   * `probe_p413_cov_text_hit_test_inverts_caret_rect` ties `caret_rect`
//!     to `hit_test` (click round-trip), not to `selection_rects`.
//!   * `text_layout_engine.rs` exercises caret/selection independently,
//!     never one CONTAINED BY the other.
//!   No existing test relates `caret_rect` geometry to `selection_rects`
//!   geometry. This is the first.
//!
//! ## Expected (correct behavior)
//! GREEN: the caret for an in-range offset lies inside the selection
//! rectangle for that range (x within the rect's horizontal span, y span
//! within the rect's vertical span). If the caret falls OUTSIDE every
//! selection sub-rect — to the left/right of the highlight, or above/below
//! its line band — that is a RED witness of inconsistent shared-backing
//! geometry (a NEW bug beyond the known set). Keep it honest: do NOT fix /
//! weaken / `#[ignore]`.
//!
//! ## CI-host guard
//! Caret/selection geometry is produced only by the Skia textlayout path
//! (a hard dependency of the crate). On a
//! zero-advance CI fallback font, the selection rect collapses to zero
//! width and there is no horizontal containment to observe — we detect that
//! (selection width ≈ 0) and skip rather than assert a vacuous truth. A
//! genuine geometry inconsistency with real glyphs still produces a
//! positive-width selection and trips the checks below.

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

    /// Pure-ASCII LTR run, 8 single-byte graphemes: every byte offset
    /// 0..=8 is a valid grapheme boundary. Selecting 1..6 is a strict
    /// interior range; byte 3 sits well inside it.
    const TEXT: &str = "abcdefgh";
    /// Selection range (byte offsets) — a single-line interior span.
    const SEL_START: usize = 1;
    const SEL_END: usize = 6;
    /// In-range caret offset, strictly inside SEL_START..SEL_END.
    const CARET_OFFSET: usize = 3;
    /// Containment tolerance (logical px). Skia Tight rects and the
    /// caret's leading-edge x can differ by sub-pixel rounding at the
    /// boundary; eps absorbs that without admitting a real "caret beside
    /// the highlight" failure (which would be off by a full glyph advance).
    const EPS: f32 = 0.75;

    #[test]
    fn caret_for_in_range_offset_is_enclosed_by_the_selection_rect() {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));

        // INFINITY width ⇒ no wrap ⇒ a single visual line. Guard the
        // assumption so a multi-line shaping (which could split the range
        // across rects and complicate the y-band claim) is reported.
        let para = engine.layout(
            TEXT,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert!(
            para.line_count() >= 1,
            "internal: '{TEXT}' must shape to ≥1 line; got {}",
            para.line_count()
        );
        assert_eq!(
            para.line_count(),
            1,
            "internal: '{TEXT}' at INFINITY must be a SINGLE line for this \
             cross-helper containment check; got {} lines",
            para.line_count()
        );

        let sel = para.selection_rects(SEL_START..SEL_END);
        assert!(
            !sel.is_empty(),
            "selection_rects({SEL_START}..{SEL_END}) over a single-line LTR \
             run returned NO rects — the selected span produced no geometry \
             (RED witness of a dropped/empty selection)"
        );

        let total_sel_width: f32 = sel.iter().map(|r| r.size.width).sum();

        // CI zero-advance fallback guard: if the host font shapes every
        // glyph to zero advance, the selection has zero width and there is
        // no horizontal containment to observe. Skip rather than pass
        // vacuously. (A real geometry inconsistency yields positive width.)
        if total_sel_width <= EPS {
            eprintln!(
                "skip: host font produced ~zero-width selection for \
                 '{TEXT}'[{SEL_START}..{SEL_END}] (total width={total_sel_width}); \
                 no caret/selection containment to observe. sel rects = {sel:?}"
            );
            return;
        }

        let caret = para.caret_rect(BytePos(CARET_OFFSET));

        // The caret is a zero-width vertical bar: x is a single value, y
        // spans [caret.y, caret.y + caret.h].
        let cx = caret.origin.x;
        let cy_top = caret.origin.y;
        let cy_bot = caret.origin.y + caret.size.height;

        assert!(
            caret.size.height > 0.0,
            "caret_rect(BytePos({CARET_OFFSET})) must be a real bar with \
             positive height for an in-bounds interior offset; got {caret:?}"
        );

        // Find SOME selection sub-rect that horizontally contains the
        // caret x (within eps). For a single-line pure-LTR run this is the
        // sole rect; the loop tolerates Skia splitting the range into
        // multiple sub-rects.
        let enclosing = sel.iter().find(|r| {
            let sx0 = r.origin.x;
            let sx1 = r.origin.x + r.size.width;
            cx >= sx0 - EPS && cx <= sx1 + EPS
        });

        let enclosing = enclosing.unwrap_or_else(|| {
            panic!(
                "caret for in-range offset byte {CARET_OFFSET} (x={cx}) lies \
                 OUTSIDE the horizontal span of EVERY selection sub-rect for \
                 range {SEL_START}..{SEL_END}. The caret bar sits beside the \
                 highlight, not on it — caret_rect and selection_rects \
                 disagree on geometry despite the shared get_rects_for_range \
                 backing (RED witness of a NEW inconsistency). \
                 caret = {caret:?}; selection rects = {sel:?}"
            )
        });

        // The containing sub-rect must also vertically ENCLOSE the caret's
        // y span: the caret bar lives on the same line band as the
        // highlight, not above/below it.
        let sy0 = enclosing.origin.y;
        let sy1 = enclosing.origin.y + enclosing.size.height;
        assert!(
            cy_top >= sy0 - EPS && cy_bot <= sy1 + EPS,
            "caret y span [{cy_top}, {cy_bot}] is NOT within the selection \
             rect's vertical band [{sy0}, {sy1}] (±{EPS}). The caret bar for \
             an in-range offset escapes the highlight's line band — \
             caret_rect and selection_rects disagree on the line geometry \
             (RED witness). caret = {caret:?}; enclosing sel rect = \
             {enclosing:?}; all sel rects = {sel:?}"
        );

        // Independent cross-check that the containment is MEANINGFUL, not a
        // degenerate "everything at x=0" pass: the caret x must be strictly
        // to the right of the selection's left edge (byte 3 sits after the
        // selection's start byte 1) and strictly left of its right edge
        // (byte 3 is before the selection's end byte 6). This is the
        // non-vacuous core — it would FAIL if every rect collapsed to one x.
        let total_left = sel.iter().map(|r| r.origin.x).fold(f32::INFINITY, f32::min);
        let total_right = sel
            .iter()
            .map(|r| r.origin.x + r.size.width)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            cx > total_left + EPS && cx < total_right - EPS,
            "caret for interior byte {CARET_OFFSET} (x={cx}) must sit \
             STRICTLY between the selection's left edge ({total_left}) and \
             right edge ({total_right}) — byte 3 is interior to bytes 1..6, \
             so its caret cannot hug either selection boundary. A failure \
             here means the geometry collapsed (vacuous) or the offset \
             mapping is wrong. sel rects = {sel:?}; caret = {caret:?}"
        );
    }
}
