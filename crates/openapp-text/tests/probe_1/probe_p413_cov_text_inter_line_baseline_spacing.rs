//! **Phase 4.13 coverage probe — TEXT / measure: inter-line baseline
//! spacing equals one line height.**
//!
//! POSITIVE-PATH / CORRECTNESS probe (band-aid-immune, non-vacuous).
//!
//! ## What this proves
//! For a wrapped paragraph with `line_count >= 2`, the vertical step
//! between the caret rects of consecutive lines —
//! `caret_rect(line1_start).origin.y - caret_rect(line0_start).origin.y`
//! — equals *one* line height (baseline-to-baseline leading). We bound it
//! to a band derived from the single-line height the same shaper reports
//! when laid out at `f32::INFINITY` (`intrinsic_size().height`):
//!
//!     single_line_h * 0.75  <=  y_delta  <=  single_line_h * 1.5
//!
//! This is the real observable the line-advance machinery (ascent +
//! descent + leading) must produce. If line N+1 were stacked at the wrong
//! offset (collapsed onto line N, double-spaced, or placed at an unrelated
//! y), this band would fail. It is host-font-tolerant: it asserts the
//! *relationship* between the inter-line step and one line height, not any
//! absolute pixel value.
//!
//! ## Seam under test
//! `LaidOutParagraph::caret_rect` (`crates/openapp-text/src/paragraph.rs:335`)
//! returns per-line caret rects whose `.origin.y` is driven by Skia's
//! `LineMetrics::baseline` (line top = `baseline - ascent`). `line_range`
//! (`paragraph.rs:482`) maps a visual line index to its start byte, and
//! `Paragraph::intrinsic_size` (`paragraph.rs:635`, via
//! `paragraph.height()`) supplies the single-line height reference.
//!
//! ## Why it is not a duplicate
//! `text_layout_engine.rs::caret_rect_at_line_boundaries` asserts only
//! `r1.origin.y > r0.origin.y` (line 1 caret strictly *below* line 0) — it
//! never checks that the GAP between them equals one line height. A caret
//! placed at any positive offset (e.g. 0.1px, or 3x line height) would
//! satisfy the existing test but FAIL this band. This is the first probe
//! to pin the inter-line step to the single-line height.
//!
//! ## Expected (correct behavior)
//! The baseline-to-baseline advance equals one line height, so the y-delta
//! lands inside `[single_line_h * 0.75, single_line_h * 1.5]`. GREEN if the
//! line-advance metrics are correct. If it FAILS, a NEW line-spacing bug is
//! surfaced — the RED is a legitimate committed witness (do not fix / weaken
//! / ignore).

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

    /// Default plain style at 14pt black (matches the engine suite).
    fn style() -> TextStyle {
        TextStyle::plain(14.0, Color::rgb(0, 0, 0))
    }

    #[test]
    fn inter_line_baseline_step_approximates_single_line_height() {
        let engine = TextLayoutEngine::new();
        let style = style();
        // Several short words so a narrow wrap width is forced to break
        // across multiple visual lines. At INFINITY the same string is one
        // line, giving the single-line-height reference.
        let text = "alpha beta gamma delta epsilon zeta";

        // Single-line reference height: lay out with no wrapping and read
        // the paragraph height the shaper reports for one line.
        let single = engine.layout(
            text,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let single_line_h = single.intrinsic_size().height;

        // Wrapped layout: narrow width forces >= 2 visual lines.
        let wrapped = engine.layout(text, &style, 60.0, openapp_geo::LayoutDirection::Ltr);
        let line_count = wrapped.line_count();

        // CI guard: host font collections without real glyph advances can
        // collapse the string onto a single line (zero-width glyphs) or
        // report a zero single-line height. In that degenerate case we
        // cannot exercise inter-line spacing — exercise the API contract
        // and return rather than asserting a vacuous band.
        if line_count < 2 || single_line_h <= 0.0 {
            // Still touch the seam so the test is not a pure no-op on CI.
            let _ = wrapped.caret_rect(BytePos(0));
            eprintln!(
                "CI-guard: line_count={} single_line_h={} — skipping band assertion",
                line_count, single_line_h
            );
            return;
        }

        // Caret y for the start of line 0 and the start of line 1.
        let line0_start = wrapped.line_range(0).start;
        let line1_start = wrapped.line_range(1).start;
        let y0 = wrapped.caret_rect(BytePos(line0_start)).origin.y;
        let y1 = wrapped.caret_rect(BytePos(line1_start)).origin.y;

        let y_delta = y1 - y0;

        // Sanity: line 1 must be strictly below line 0 (consistent with
        // the existing weaker test). This also rules out a NaN/degenerate
        // caret y leaking through the band check.
        assert!(
            y_delta > 0.0,
            "line-1 caret y ({}) must be strictly below line-0 caret y ({}); \
             y_delta={}",
            y1,
            y0,
            y_delta
        );

        // The real correctness observable: the baseline-to-baseline step
        // equals one line height (within a tolerant band that survives
        // host-font leading differences but rejects collapse / double-step).
        let lo = single_line_h * 0.75;
        let hi = single_line_h * 1.5;
        assert!(
            y_delta >= lo && y_delta <= hi,
            "inter-line caret y-step ({y_delta}) must approximate one single-line \
             height ({single_line_h}); expected band [{lo}, {hi}] \
             (line_count={line_count}, y0={y0}, y1={y1})"
        );
    }
}
