//! Phase 4.13 COVERAGE — TEXT/SHAPING: height grows MONOTONICALLY
//! (non-decreasing) across a DESCENDING width sequence, with a strict
//! increase from infinite width to the narrowest width.
//!
//! SEAM: `TextLayoutEngine::layout(s, &style, width).intrinsic_size().height`
//! (openapp-text `layout.rs:131` -> `paragraph.rs:640`
//! `intrinsic_size().height = p.height()`).
//!
//! WHY THIS IS NEW (dedup vs probe_p413_text_shaping_oracle.rs):
//! `shaping_oracle_narrower_width_never_shrinks_height` only compares a
//! SINGLE pair — INFINITY vs width=60 — plus a >=2x band at 60. It does
//! NOT exercise the reflow curve across the full width range. A shaper
//! that was monotone only at that one pair (e.g. correct at INF and at
//! 60 but with a NON-monotone dip at an intermediate width like 100 or
//! 30) would pass the oracle yet still be wrong. This probe pins the
//! reflow as monotone in height across a DESCENDING width VECTOR
//! [INF, 160, 100, 60, 30]: each narrower width must report a height
//! that is >= the next-wider width's height (pairwise), and the
//! narrowest must be strictly TALLER than the infinite-width single
//! line.
//!
//! POSITIVE-PATH / CORRECTNESS: this is the *expected* behavior of a
//! correct shaper — narrowing a layout width can only ADD line breaks,
//! never remove them, so the measured height is non-decreasing as width
//! shrinks. We assert the REAL observable (`intrinsic_size().height`),
//! not a proxy.
//!
//! NON-VACUITY: the narrowest width is tied to `line_count() >= 2`, so
//! the strict-growth claim rests on a genuinely-wrapped paragraph and
//! cannot be satisfied by a degenerate all-on-one-line shape.
//!
//! Status target: GREEN (Skia's textlayout shaping is the oracle and
//! reflow is monotone). If it FAILS it is a NEW honest RED witness of a
//! non-monotone reflow defect — do not weaken, do not fix.

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// A plain black style at the given size.
    fn style_at(font_size: f32) -> TextStyle {
        TextStyle::plain(font_size, Color::rgb(0, 0, 0))
    }

    /// Float-comparison slack. Heights are reported in logical pixels;
    /// a tiny epsilon absorbs sub-pixel rounding while staying far
    /// tighter than one line-height so a real reflow dip cannot hide.
    const EPS: f32 = 0.25;

    #[test]
    fn height_is_monotone_across_descending_width_sequence() {
        let engine = TextLayoutEngine::new();
        let style = style_at(16.0);

        // Enough short words that the string keeps acquiring NEW line
        // breaks as the width tightens — so intermediate widths are
        // genuinely distinct reflow points, not all already-wrapped.
        let text = "alpha beta gamma delta epsilon zeta eta theta iota kappa";

        // DESCENDING width sequence: infinite (no wrap) down to a very
        // narrow column. As width shrinks, height must be non-decreasing.
        let widths = [f32::INFINITY, 160.0_f32, 100.0, 60.0, 30.0];

        // Collect the measured height + line count at each width.
        let mut heights: Vec<f32> = Vec::with_capacity(widths.len());
        let mut line_counts: Vec<usize> = Vec::with_capacity(widths.len());
        for &w in &widths {
            let para = engine.layout(text, &style, w, openapp_geo::LayoutDirection::Ltr);
            heights.push(para.intrinsic_size().height);
            line_counts.push(para.line_count());
        }

        // Anchor: the infinite-width single line is a real, non-collapsed
        // height (ties the monotonicity claim to a genuine observable,
        // not 0-vs-0). At INFINITY the whole string stays on one line.
        let infinite_h = heights[0];
        assert!(
            infinite_h >= style.font_size,
            "infinite-width single-line height must be >= font_size; \
             got {infinite_h} (font_size={})",
            style.font_size
        );
        assert_eq!(
            line_counts[0], 1,
            "at INFINITY width the whole string must stay on ONE line; \
             got {} lines",
            line_counts[0]
        );

        // PAIRWISE MONOTONICITY: walking from wider to narrower, each
        // step's height must be >= the previous (wider) step's height.
        // This is the claim the single-pair oracle does NOT make — it
        // catches a non-monotone DIP at any intermediate width.
        for i in 1..widths.len() {
            let wider_h = heights[i - 1];
            let narrower_h = heights[i];
            assert!(
                narrower_h >= wider_h - EPS,
                "reflow is non-monotone: narrowing width from {} to {} \
                 SHRANK the measured height ({wider_h} -> {narrower_h}). \
                 full heights={heights:?} line_counts={line_counts:?} \
                 widths={widths:?}",
                widths[i - 1],
                widths[i],
            );
        }

        // NON-VACUITY: the narrowest width must genuinely wrap onto
        // multiple lines, otherwise the strict-growth check below would
        // be hollow.
        let narrowest_lc = *line_counts.last().unwrap();
        assert!(
            narrowest_lc >= 2,
            "the narrowest width ({}) must force the string to wrap \
             (>= 2 lines); got {narrowest_lc} lines",
            widths[widths.len() - 1]
        );

        // STRICT GROWTH end-to-end: the narrowest width's height must be
        // STRICTLY greater than the infinite-width single-line height —
        // proving the reflow across the FULL range actually added height,
        // not merely held flat.
        let narrowest_h = *heights.last().unwrap();
        assert!(
            narrowest_h > infinite_h + EPS,
            "height across the full range must grow strictly from \
             infinite-width to narrowest: narrowest={narrowest_h} \
             not > infinite={infinite_h}. heights={heights:?}",
        );

        // And the wrapped paragraph at the narrowest width is at least a
        // full extra line taller than the single-line height — the added
        // lines are reflected in the measured Size, not absorbed.
        assert!(
            narrowest_h >= infinite_h * 2.0,
            "a >=2-line wrapped paragraph must be at least 2x the \
             single-line height; narrowest={narrowest_h} infinite={infinite_h}",
        );
    }
}
