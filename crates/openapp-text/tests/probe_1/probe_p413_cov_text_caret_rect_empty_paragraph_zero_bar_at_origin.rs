//! **P4.13 coverage probe [text/measure] — `caret_rect` of an EMPTY
//! paragraph is the documented zero-width, full-line-height bar at the
//! origin: `Rect::new(0, 0, 0, paragraph.height())`.**
//!
//! POSITIVE-PATH correctness probe for the explicit empty-paragraph
//! contract branch in `LaidOutParagraph::caret_rect`
//! (`crates/openapp-text/src/paragraph.rs:362` — the `text_len == 0`
//! arm). That arm is a documented, hand-synthesised path (Skia returns
//! an empty rect set for the `0..1` range of an empty paragraph, so the
//! engine fabricates `Rect::new(0.0, 0.0, 0.0, paragraph.height())`).
//! It is the geometry a TextField/TextArea uses to draw the blinking
//! caret in an EMPTY field — the most common real editor state — yet no
//! test exercises it.
//!
//! ASSERT (meaningful correctness), on `r = empty.caret_rect(BytePos(0))`:
//!   1. `r.origin.x == 0.0` AND `r.origin.y == 0.0` — the caret sits at
//!      the top-left of the (empty) text box, exactly as documented. A
//!      regression that placed the empty caret at some glyph-derived or
//!      stale offset would move x or y off origin and FAIL here.
//!   2. `r.size.width == 0.0` — a caret is a zero-width bar; the consumer
//!      fills it to 1–2px. A regression returning a glyph advance / a
//!      space width would make this non-zero and FAIL.
//!   3. `r.size.height` is FINITE, `>= 0.0`, AND equals the empty
//!      paragraph's own `intrinsic_size().height` (the empty line slot
//!      the shaper reserves). This is the load-bearing tie: the branch
//!      returns `paragraph.height()`, so the caret bar must be exactly
//!      as tall as one empty line. If the empty caret height ever
//!      diverged from the paragraph's reserved line height (collapsed to
//!      0 while the paragraph reserved a slot, or vice-versa), this
//!      equality FAILS — band-aid-immune.
//!
//! DEDUP: NO existing test feeds the EMPTY string to `caret_rect`. The
//! caret tests in `text_layout_engine.rs`
//! (`caret_rect_at_line_boundaries`, `caret_rect_after_last_char_is_non_zero_height`,
//! `from_simple_string_paragraph_supports_caret_rect`) all use NON-empty
//! content ("hi"/multi-line) and assert only `height > 0` + y-ordering —
//! they exercise the after-last-char and normal Skia arms, never the
//! `text_len == 0` arm. `probe_p413_cov_text_caret_height_scales_with_font_size.rs`
//! shapes the non-empty word "Probe". `probe_p413_cov_text_empty_string_shape.rs`
//! shapes the empty string but asserts `intrinsic_size()` (the paragraph
//! box), NOT `caret_rect` (the caret bar) — a different observable and a
//! different code path. This probe is the only one on the empty-paragraph
//! caret branch, and it additionally TIES the caret height to the
//! paragraph height (a relationship nothing else checks).
//!
//! EXPECTED (correct behavior): a zero-width caret bar at (0,0) whose
//! height is the empty line slot. GREEN if the empty-caret contract
//! holds; if any of the four shape/position/height claims fails, the
//! probe is an HONEST RED witness of a NEW empty-caret defect — do NOT
//! fix, do NOT weaken, do NOT #[ignore].
//!
//! SEAM-TEST-TAXONOMY: cell=text/measure; kind=positive-path-correctness;
//! mechanism=caret-rect-empty-paragraph-is-zero-width-bar-at-origin-with-line-height

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

    /// Assertion 1+2: the empty-paragraph caret is a zero-width bar
    /// pinned to the origin (0, 0).
    #[test]
    fn empty_paragraph_caret_is_zero_width_bar_at_origin() {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(32.0, Color::rgb(0, 0, 0));

        // Shape the EMPTY string through the real engine at no-wrap width.
        // This drives the `text_len == 0` arm of `caret_rect`.
        let empty = engine.layout("", &style, f32::INFINITY, openapp_geo::LayoutDirection::Ltr);
        let r = empty.caret_rect(BytePos(0));

        // 1) Pinned to the top-left of the (empty) text box.
        assert_eq!(
            r.origin.x, 0.0,
            "empty-paragraph caret must sit at x=0 (leading edge of the \
             empty line); got origin.x={}",
            r.origin.x
        );
        assert_eq!(
            r.origin.y, 0.0,
            "empty-paragraph caret must sit at y=0 (top of the first \
             line); got origin.y={}",
            r.origin.y
        );

        // 2) A caret is a zero-WIDTH bar (the consumer fills it to 1-2px).
        //    A regression returning a glyph/space advance would be > 0.
        assert_eq!(
            r.size.width, 0.0,
            "empty-paragraph caret must be zero-width (no glyph advance); \
             got size.width={}",
            r.size.width
        );

        // Sanity: the height is at least finite and non-negative even
        // here (full structural claim is in the next test).
        assert!(
            r.size.height.is_finite() && r.size.height >= 0.0,
            "empty-paragraph caret height must be finite and >= 0; got \
             size.height={}",
            r.size.height
        );
    }

    /// Assertion 3: the empty-caret HEIGHT equals the empty paragraph's
    /// own reserved line height — the branch returns `paragraph.height()`,
    /// so the caret bar is exactly one empty line tall.
    #[test]
    fn empty_paragraph_caret_height_equals_empty_line_height() {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(32.0, Color::rgb(0, 0, 0));

        let empty = engine.layout("", &style, f32::INFINITY, openapp_geo::LayoutDirection::Ltr);

        // The caret bar's height comes straight from `paragraph.height()`
        // (paragraph.rs:363). `intrinsic_size().height` is the public
        // window onto that same paragraph box height, so the empty caret
        // must be EXACTLY as tall as the empty paragraph — not a stale
        // default, not a collapsed 0 while the paragraph reserved a slot.
        let caret_h = empty.caret_rect(BytePos(0)).size.height;
        let para_h = empty.intrinsic_size().height;

        assert_eq!(
            caret_h, para_h,
            "empty-paragraph caret height ({caret_h}) must equal the empty \
             paragraph's own line height ({para_h}) — the branch returns \
             paragraph.height(); a divergence is a NEW empty-caret defect"
        );

        // Host-portable floor: when a real system font is present the
        // empty line slot is one em tall, so the caret bar tracks it.
        // On a font-less host the shaper may yield a degenerate
        // zero-height line box; in that case the equality above already
        // held (0 == 0) and the em-band claim is meaningless, so skip it.
        if caret_h == 0.0 {
            eprintln!(
                "skipping empty-caret em-band: host produced a zero-height \
                 empty line box (no usable system font)"
            );
            return;
        }
        // A real empty line is at least one em tall and not a runaway box.
        assert!(
            (32.0..=64.0).contains(&caret_h),
            "empty-paragraph caret height ({caret_h}) should be one line of \
             the 32pt font (within [32, 64]); a collapse undershoots, a \
             runaway overshoots"
        );
    }
}
