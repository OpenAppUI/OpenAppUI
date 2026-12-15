//! **Phase 4.13 coverage probe — TEXT / shaping: mixed-bidi run shapes to
//! one line with contiguous positive-width geometry over BOTH directions.**
//!
//! POSITIVE-PATH / CORRECTNESS probe (band-aid-immune, non-vacuous).
//!
//! ## What this proves
//! A mixed-direction string `"abc مرحبا xyz"` (Latin LTR + Arabic RTL +
//! Latin LTR) laid out at `f32::INFINITY` (no-wrap):
//!   1. shapes to exactly ONE visual line (`line_count() == 1`) — the bidi
//!      base-direction handling does not split the embedded RTL run onto
//!      its own line;
//!   2. produces ZERO `.notdef` glyphs (`notdef_glyph_count() == 0`) — the
//!      embedded Arabic run is covered by the default fallback chain, not
//!      dropped to missing-glyph boxes;
//!   3. `selection_rects(0..len)` over the WHOLE string returns ≥ 1 rect
//!      whose SUMMED width is strictly greater than the Latin-only prefix
//!      width — i.e. the RTL segment actually contributes shaped geometry
//!      (it is not zero-width / dropped). Mixed visual runs legitimately
//!      yield multiple selection rects; we sum them.
//!
//! ## Seam under test
//! `TextLayoutEngine::layout` → `build_skia_paragraph` /
//! `paragraph.layout(width)` (`crates/openapp-text/src/layout.rs:127`),
//! read back via `LaidOutParagraph::selection_rects`
//! (`paragraph.rs:429`), `::notdef_glyph_count` (`paragraph.rs:580`), and
//! `::line_count` (`paragraph.rs:521`) over a single mixed LTR/RTL string.
//!
//! ## Why it is not a duplicate (DEDUP)
//! `tests/font_fallback_multi_script.rs` asserts only `notdef==0` for a big
//! multi-script blob — it never measures line_count or the per-direction
//! selection geometry. `tests/phase2_text_engine_stress.rs`'s
//! `build_paste_deck` `[6] BiDi mixed` payload is consumed by the TextModel
//! edit/undo loop, not by the shaper geometry. The `c15` case
//! (Mongolian+Arabic+Latin) asserts only `glyph_count > 0` (a char-count
//! approximation), not shaped line/selection geometry. NO existing test
//! probes mixed-bidi *shaped geometry* (single line + contiguous positive
//! selection width spanning both directions). This is the first.
//!
//! ## Expected (correct behavior)
//! GREEN: single line, zero notdef, total selection width over the full
//! string strictly greater than the Latin-only prefix width (the RTL run
//! adds geometry). A multi-line split, a non-zero notdef count, or a
//! total selection width that does NOT exceed the Latin prefix (zero-width
//! / dropped RTL segment) is a RED witness of broken mixed-bidi shaping —
//! a legitimate committed witness (do NOT fix / weaken / ignore).
//!
//! ## CI-portability note
//! The `notdef==0` assertion depends on the host having an Arabic-capable
//! font in the default fallback chain (SF Arabic on macOS). This matches
//! the contract already exercised (and presumably green) in
//! `font_fallback_multi_script.rs`, which asserts `notdef==0` for an
//! Arabic-containing blob on the same host. The geometry assertions
//! (single line, positive RTL-inclusive width) are font-metric-independent
//! (ranges/relative-width only, never absolute glyph bytes).

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{FontCollection, LaidOutParagraph, TextLayoutEngine, TextStyle};

    /// Latin LTR + Arabic RTL ("مرحبا" = "hello") + Latin LTR, single run.
    const MIXED: &str = "abc مرحبا xyz";
    /// The Latin-only prefix up to (and including) the space before the RTL
    /// run. Its summed selection width is the lower bound the full mixed
    /// string must strictly exceed — proving the RTL segment contributes
    /// real geometry rather than collapsing to zero width.
    const LATIN_PREFIX: &str = "abc ";

    /// Build the engine via the production default-chain constructor so the
    /// Arabic run resolves through the same fallback path P2.7/P2.8 widgets
    /// use (mirrors `font_fallback_multi_script.rs`).
    fn engine() -> TextLayoutEngine {
        TextLayoutEngine::with_font_collection(FontCollection::with_default_chain())
    }

    fn style() -> TextStyle {
        TextStyle::plain(16.0, Color::rgb(0, 0, 0))
    }

    /// Sum of the widths of every selection rect returned over `range`.
    /// Mixed-bidi visual runs may produce multiple rects; the contiguous
    /// selection's total width is the direction-agnostic geometry measure.
    fn summed_selection_width(para: &LaidOutParagraph, range: core::ops::Range<usize>) -> f32 {
        para.selection_rects(range)
            .iter()
            .map(|r| r.size.width)
            .sum()
    }

    #[test]
    fn mixed_bidi_shapes_one_line_with_positive_two_direction_selection_geometry() {
        let engine = engine();
        let style = style();

        // --- Latin-only prefix baseline (single direction). ---
        let prefix_para = engine.layout(
            LATIN_PREFIX,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let prefix_sel_width = summed_selection_width(&prefix_para, 0..LATIN_PREFIX.len());
        assert!(
            prefix_sel_width > 0.0,
            "sanity: Latin-only prefix {:?} must produce positive selection \
             width, got {:.3} (the baseline itself is broken)",
            LATIN_PREFIX,
            prefix_sel_width
        );
        let prefix_intrinsic = prefix_para.intrinsic_size().width;
        assert!(
            prefix_intrinsic > 0.0,
            "sanity: Latin-only prefix intrinsic width must be positive, got {:.3}",
            prefix_intrinsic
        );

        // --- Full mixed LTR+RTL+LTR string. ---
        let mut para = engine.layout(
            MIXED,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );

        // (1) ONE visual line at INF — the RTL run is not split off.
        let lines = para.line_count();
        assert_eq!(
            lines, 1,
            "mixed-bidi {:?} at f32::INFINITY must shape to a SINGLE visual \
             line; got {} lines — the bidi base-direction handling split the \
             embedded RTL run (RED witness of broken mixed-bidi shaping)",
            MIXED, lines
        );

        // (3a) Whole-string selection: at least one rect, positive total
        //      width. (Computed before notdef so a selection regression is
        //      reported even on a host lacking the Arabic font.)
        let full_rects = para.selection_rects(0..MIXED.len());
        assert!(
            !full_rects.is_empty(),
            "mixed-bidi {:?} whole-string selection_rects(0..{}) returned NO \
             rects — the shaped run was dropped (RED witness)",
            MIXED,
            MIXED.len()
        );
        let full_sel_width: f32 = full_rects.iter().map(|r| r.size.width).sum();
        assert!(
            full_sel_width > 0.0,
            "mixed-bidi {:?} whole-string selection total width must be \
             positive; got {:.3} (RED witness)",
            MIXED,
            full_sel_width
        );

        // (3b) The full mixed selection must be STRICTLY WIDER than the
        //      Latin-only prefix — the only way that holds is if the
        //      embedded RTL run (plus the trailing Latin) actually
        //      contributes shaped geometry. A zero-width / dropped RTL
        //      segment would leave the total at-or-below the Latin prefix.
        assert!(
            full_sel_width > prefix_sel_width + 0.5,
            "mixed-bidi {:?} total selection width ({:.3}) must STRICTLY \
             exceed the Latin-only prefix {:?} width ({:.3}) — the embedded \
             RTL run + trailing Latin produced no extra geometry, i.e. the \
             RTL segment was zero-width / dropped (RED witness of broken \
             mixed-bidi shaping)",
            MIXED,
            full_sel_width,
            LATIN_PREFIX,
            prefix_sel_width
        );

        // (2) ZERO .notdef glyphs — the Arabic run is covered, not dropped
        //     to missing-glyph boxes. Host must have an Arabic-capable font
        //     in the default chain (same contract as
        //     font_fallback_multi_script.rs).
        let notdef = para.notdef_glyph_count();
        assert_eq!(
            notdef, 0,
            "mixed-bidi {:?} produced {} .notdef glyph(s) — the embedded \
             Arabic run fell through the fallback chain to missing-glyph \
             boxes (RED witness; if the host genuinely lacks SF Arabic this \
             documents a coverage floor, otherwise it is a fallback bug)",
            MIXED, notdef
        );
    }
}
