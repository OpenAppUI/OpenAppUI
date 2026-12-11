//! Phase 4.13 COVERAGE probe — TEXT / shaping: explicit `'\n'`
//! hard-break content grows the shaped height by line count.
//!
//! POSITIVE-PATH CORRECTNESS (GREEN-expected; the shaper is the
//! oracle). At `f32::INFINITY` width there is NO soft wrap, so the
//! ONLY way `"A\nA\nA"` becomes three visual lines is the explicit
//! hard newlines. This isolates hard-break handling from the
//! width-driven wrapping the existing suite already covers.
//!
//! SEAM:
//!   - `TextLayoutEngine::layout(text, &style, width)`  (layout.rs:127)
//!     builder.add_text honors `\n` hard breaks.
//!   - `LaidOutParagraph::line_count()`  (paragraph.rs:521) ->
//!     `paragraph.line_number()` (counts hard-break-terminated lines).
//!   - `LaidOutParagraph::intrinsic_size().height` (paragraph.rs:635-642)
//!     -> Skia `paragraph.height()`.
//!
//! DEDUP — NOT covered by the existing suite:
//!   * `text_layout_engine.rs` covers SOFT-wrap (`width=50` ->
//!     `line_count >= 2`) and `width=INFINITY` single-line for a
//!     no-newline string, but NEVER a string containing an explicit
//!     `'\n'`.
//!   * The T3 oracle (`probe_p413_text_shaping_oracle.rs`) covers
//!     single-line height + soft-wrap reflow MONOTONICITY only; it
//!     never feeds a hard newline.
//!   No existing test asserts hard-break height-by-line-count.
//!
//! OBSERVABLE (band-aid-immune, not vacuous):
//!   1. `line_count("A\nA\nA", INFINITY) == 3` (hard breaks produce
//!      exactly N lines with NO soft wrap available).
//!   2. The 3-line height is `>= 2.8 *` the single-line height (a
//!      collapsed / single-line shape — which would mean hard breaks
//!      were dropped — cannot pass).
//!   3. The 3-line height is `~= 3 *` single-line height within a
//!      modest tolerance band (line stacking is linear; not, say, a
//!      runaway 5x).
//!   4. The single-line control reports `line_count == 1` (anchors the
//!      "3x" claim to a genuine one-line baseline, not 0-vs-0).
//!
//! Status: GREEN expected (Skia shaping honors hard breaks).

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// Plain black style at the given size.
    fn style_at(font_size: f32) -> TextStyle {
        TextStyle::plain(font_size, Color::rgb(0, 0, 0))
    }

    #[test]
    fn hard_newlines_produce_n_lines_and_n_times_height_at_infinity() {
        let engine = TextLayoutEngine::new();
        // 32pt so the per-line height is comfortably above sub-pixel
        // rounding; the same word "A" on every line keeps soft-wrap
        // impossibility trivially true (one short word never wraps).
        let style = style_at(32.0);

        // CONTROL: a single "A" at INFINITY width is exactly one line.
        let single = engine.layout(
            "A",
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let single_lc = single.line_count();
        let single_h = single.intrinsic_size().height;

        assert_eq!(
            single_lc, 1,
            "control: single 'A' at INFINITY must be exactly 1 line; got {single_lc}"
        );
        // Anchor the multiple to a genuine, non-collapsed baseline.
        assert!(
            single_h >= style.font_size,
            "control single-line height must be >= font_size ({}); got {single_h}",
            style.font_size
        );

        // SUBJECT: the same word on three explicit hard-newline lines.
        // At INFINITY width there is no soft wrap, so the ONLY way this
        // reaches three visual lines is the explicit '\n' breaks.
        let multi = engine.layout(
            "A\nA\nA",
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let multi_lc = multi.line_count();
        let multi_h = multi.intrinsic_size().height;

        // (1) Exactly three lines — hard breaks honored, none dropped.
        assert_eq!(
            multi_lc, 3,
            "'A\\nA\\nA' at INFINITY must produce exactly 3 lines from hard \
             breaks (no soft wrap is possible); got {multi_lc}"
        );

        // (2) Height grew by line count: at least ~2.8x the single line.
        // A collapsed / single-line height (hard breaks ignored) would
        // be ~1x and fail this floor.
        assert!(
            multi_h >= 2.8 * single_h,
            "3-line hard-break height must be >= 2.8x single-line height: \
             multi_h={multi_h}, single_h={single_h} (>= {})",
            2.8 * single_h
        );

        // (3) Height is ~= 3x single (linear stacking). Tolerance band
        // accommodates inter-line leading that does not multiply with
        // line count identically; a runaway (e.g. 5x) or shortfall is
        // rejected. Band: [2.7x .. 3.3x].
        let ratio = multi_h / single_h;
        assert!(
            (2.7..=3.3).contains(&ratio),
            "3-line / 1-line height ratio must be ~3 (within [2.7, 3.3]); \
             got ratio={ratio} (multi_h={multi_h}, single_h={single_h})"
        );
    }
}
