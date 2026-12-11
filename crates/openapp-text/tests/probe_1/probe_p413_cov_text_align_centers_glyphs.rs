//! **Phase 4.13 coverage probe — TEXT / shaping: `text_align` actually
//! shifts glyph x.**
//!
//! POSITIVE-PATH / CORRECTNESS probe (band-aid-immune, non-vacuous).
//!
//! ## What this proves
//! `TextAlign::Center` *horizontally centers* a short run within a fixed
//! layout width, and `TextAlign::End` *right-aligns* it — observed via the
//! first glyph's x-origin (`caret_rect(BytePos(0)).origin.x`, with a
//! `selection_rects(0..n)` cross-check). This is a clean, host-font-
//! independent alignment observable: it asserts the *relative* x shift the
//! paragraph-style align produces, not any absolute glyph rasterization.
//!
//! ## Seam under test
//! `build_skia_paragraph`'s `ParagraphStyle::set_text_align` mapping
//! (`crates/openapp-text/src/layout.rs:279-286`) flowing through to
//! `LaidOutParagraph::caret_rect` (`paragraph.rs:335`) /
//! `LaidOutParagraph::selection_rects` (`paragraph.rs:429`).
//!
//! ## Why it is not a duplicate
//! The existing `text_layout_engine.rs` caret/selection tests use only the
//! default (`Start`) plain style. `tests/v23_widget_showcase_modernized_layout.rs`
//! scans the left half *assuming* Start. `tests/p1_8_6_visual_smoke.rs`
//! renders `"Centered"` but asserts only pixel *presence*. NO existing test
//! asserts that align shifts glyph x. This is the first.
//!
//! ## Expected (correct behavior)
//! For the same text at a wide fixed width `W`, content width `c`:
//!   - Start: first-glyph x ≈ 0
//!   - Center: first-glyph x ≈ (W − c) / 2   (strictly between Start & End)
//!   - End: first-glyph x ≈ (W − c)          (largest)
//! Strict ordering `start_x < center_x < end_x`, and `center_x` near the
//! midpoint `(start_x + end_x) / 2`.
//!
//! GREEN if alignment works. If it FAILS, a NEW alignment bug is surfaced —
//! the RED is a legitimate committed witness (do not fix / weaken / ignore).

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{BytePos, TextAlign, TextLayoutEngine, TextStyle};

    /// A short run laid out far inside a wide width so the alignment slack
    /// `(W − content)` is large and unambiguous.
    const TEXT: &str = "Hi";
    const WIDTH: f32 = 400.0;

    /// Build a 14pt black style with the given alignment; all other fields
    /// are identical so the *only* variable is `align`.
    fn styled(align: TextAlign) -> TextStyle {
        let mut s = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
        s.align = align;
        s
    }

    /// First-glyph x-origin via `caret_rect(BytePos(0))`.
    fn first_glyph_caret_x(align: TextAlign) -> f32 {
        let engine = TextLayoutEngine::new();
        let para = engine.layout(
            TEXT,
            &styled(align),
            WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        );
        para.caret_rect(BytePos(0)).origin.x
    }

    /// First-glyph x-origin via `selection_rects(0..TEXT.len())` (the
    /// leftmost selection box on the single line). Cross-checks the caret
    /// path against an independent rect-producing API.
    fn first_glyph_selection_x(align: TextAlign) -> Option<f32> {
        let engine = TextLayoutEngine::new();
        let para = engine.layout(
            TEXT,
            &styled(align),
            WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        );
        para.selection_rects(0..TEXT.len())
            .first()
            .map(|r| r.origin.x)
    }

    /// Content width the shaper produced (no wrapping), used to compute the
    /// expected alignment slack `(WIDTH − content)`.
    fn content_width() -> f32 {
        let engine = TextLayoutEngine::new();
        let para = engine.layout(
            TEXT,
            &styled(TextAlign::Start),
            WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        );
        para.intrinsic_size().width
    }

    #[test]
    fn text_align_center_centers_and_end_right_aligns_first_glyph_x() {
        let start_x = first_glyph_caret_x(TextAlign::Start);
        let center_x = first_glyph_caret_x(TextAlign::Center);
        let end_x = first_glyph_caret_x(TextAlign::End);

        let content = content_width();

        // Guard against a host font collection that produces zero-advance
        // glyphs (no real shaping happened): with no content width there is
        // no alignment slack to observe, so the probe cannot make a
        // meaningful claim. This is the documented CI-fallback escape used
        // by the sibling engine tests — it does NOT mask a real RED, since a
        // genuine misalignment with real glyphs would still trip below.
        if content <= 1.0 {
            eprintln!(
                "skip: host font produced no content width (content={content}); \
                 no alignment slack to observe"
            );
            return;
        }

        // --- Start: first glyph hugs the left edge (x ≈ 0). ---
        assert!(
            start_x.abs() <= 1.0,
            "Start: first-glyph x should be ~0, got {start_x}"
        );

        // --- Strict alignment ordering: Start < Center < End. ---
        assert!(
            start_x < center_x,
            "Center must shift the first glyph RIGHT of Start: \
             start_x={start_x} center_x={center_x}"
        );
        assert!(
            center_x < end_x,
            "End must shift the first glyph RIGHT of Center: \
             center_x={center_x} end_x={end_x}"
        );

        // --- Center lands in the expected (W − content)/2 band. ---
        let expected_center = (WIDTH - content) / 2.0;
        let expected_end = WIDTH - content;
        // Tolerance scaled to font/host rounding: a few px is plenty since
        // the slack here is ~190px. This would FAIL if Center did not
        // actually center (e.g. mapped to Start, or a fixed inset).
        let tol = 4.0;
        assert!(
            (center_x - expected_center).abs() <= tol,
            "Center first-glyph x should be ~(W−content)/2={expected_center:.2}, \
             got {center_x:.2} (content={content:.2}, tol={tol})"
        );

        // --- End lands at (W − content). ---
        assert!(
            (end_x - expected_end).abs() <= tol,
            "End first-glyph x should be ~(W−content)={expected_end:.2}, \
             got {end_x:.2} (content={content:.2}, tol={tol})"
        );

        // --- Center is ~the midpoint of Start and End. ---
        let mid = (start_x + end_x) / 2.0;
        assert!(
            (center_x - mid).abs() <= tol,
            "Center first-glyph x should be ~midpoint of Start/End={mid:.2}, \
             got {center_x:.2} (tol={tol})"
        );

        // --- Independent cross-check via selection_rects. ---
        let sel_start = first_glyph_selection_x(TextAlign::Start);
        let sel_center = first_glyph_selection_x(TextAlign::Center);
        let sel_end = first_glyph_selection_x(TextAlign::End);
        if let (Some(ss), Some(sc), Some(se)) = (sel_start, sel_center, sel_end) {
            assert!(
                ss < sc && sc < se,
                "selection_rects must show the same Start<Center<End x shift: \
                 ss={ss} sc={sc} se={se}"
            );
            // The selection box's left edge should agree with the caret x
            // to within rounding (both come from get_rects_for_range).
            assert!(
                (sc - center_x).abs() <= tol,
                "selection_rects Center x ({sc:.2}) should agree with caret \
                 Center x ({center_x:.2})"
            );
        }
    }
}
