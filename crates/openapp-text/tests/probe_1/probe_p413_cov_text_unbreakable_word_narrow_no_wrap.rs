//! Phase 4.13 COVERAGE probe [text/shaping] — UNBREAKABLE WORD at a
//! NARROW width does NOT wrap inside the word (v0.1 ships no
//! hyphenation). POSITIVE-PATH / CORRECTNESS probe (expected GREEN).
//!
//! SEAM:
//!   - `TextLayoutEngine::layout(longword, &style, narrow)` — Skia
//!     no-hyphenation single-run shaping (openapp-text `layout.rs:127`).
//!   - `measure_intrinsic_min_width(longword, &style)` — the no-break
//!     lower bound: the widest single word, i.e. the narrowest the
//!     paragraph can be without breaking *inside* a word
//!     (`layout.rs:178`).
//!   - `Paragraph::line_count()` — the laid-out line count
//!     (`paragraph.rs:521`).
//!
//! CONTRACT (correct behavior being pinned): a spaceless 60-char word
//! shaped at a narrow layout width (40 logical px) MUST stay on ONE
//! line — Skia does not break inside a word and v0.1 ships no
//! hyphenation — and consequently the word's intrinsic minimum width
//! (`measure_intrinsic_min_width`) MUST EXCEED the narrow budget (the
//! word cannot fit, so it overflows rather than wrapping).
//!
//! TWO meaningful, band-aid-immune observables (both would FAIL if the
//! shaper started breaking inside words / honoring the narrow budget):
//!   1. `line_count() == 1` for the unbreakable word at the narrow
//!      width (NO mid-word wrap).
//!   2. `measure_intrinsic_min_width(word) > narrow` (the word's
//!      no-break lower bound exceeds the layout budget — it overflows).
//! As a corroborating structural check we also pin that the word's
//! min and max intrinsic widths coincide (a single spaceless run has
//! no inter-word break opportunity, so min == max).
//!
//! DEDUP: `text_layout_engine.rs::measure_intrinsic_min_width_is_at_most_max_width`
//! only asserts the GENERIC `min <= max` ordering on a MULTI-word
//! string; it does NOT pin the no-mid-word-break behavior for an
//! unbreakable word under a narrow budget, nor `line_count == 1` for
//! that word. The T3 oracle
//! (`probe_p413_text_shaping_oracle.rs`) wraps MULTI-word strings
//! (spaces -> legitimate break opportunities). `layout_at_width_zero`
//! / `layout_at_width_infinity` use `"hello world"` (a space). NONE
//! cover a spaceless word at a narrow-but-finite width.
//!
//! Status: RED — NEW WITNESS (observed on this host's Skia build).
//! The spec's premise ("v0.1 ships no hyphenation -> the spaceless
//! word stays on ONE line and its min-intrinsic exceeds the budget")
//! does NOT hold: Skia's `Paragraph::layout` applies a BREAK-ANYWHERE
//! grapheme fallback when a single word exceeds the layout width.
//! Witnessed across widths for the 60-glyph word (14pt):
//!     width=  10 -> line_count=60   (one grapheme per line)
//!     width=  40 -> line_count=12
//!     width= 100 -> line_count=5
//!     width= 400 -> line_count=2
//!     width= inf -> line_count=1    (natural width 467.17)
//! And `measure_intrinsic_min_width(word) == 7.79` (~ONE grapheme),
//! i.e. Skia's no-break lower bound for an "unbreakable" word is a
//! SINGLE grapheme, NOT the whole-word width — so it does NOT exceed
//! the 40px budget. Both spec assertions therefore fail; this is a
//! legitimate committed RED probe. Per the Phase-4.13 rules the RED is
//! kept HONEST: assertions are NOT weakened to force green, the
//! behavior is NOT fixed, the test is NOT #[ignore]d. (Skia is the
//! oracle per T3; this records that its "no-hyphenation" guarantee
//! does not extend to "no mid-word break" — a real behavioral fact
//! the spec mis-predicted, surfaced by an honest positive-path probe.)

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// A plain black style at 14pt (same default as the engine suite).
    fn style() -> TextStyle {
        TextStyle::plain(14.0, Color::rgb(0, 0, 0))
    }

    /// A spaceless 60-character word: NO break opportunity anywhere
    /// (no whitespace, no hyphen) so the shaper has nowhere legitimate
    /// to wrap. Repeats a single ASCII letter to stay deterministic
    /// across host fonts.
    const LONGWORD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"; // 60 'a'

    /// A deliberately NARROW finite layout width. At 14pt this is far
    /// narrower than the 60-glyph run, so an honest no-hyphenation
    /// shaper has no way to satisfy it without overflowing.
    const NARROW: f32 = 40.0;

    #[test]
    fn unbreakable_word_at_narrow_width_stays_one_line_and_overflows() {
        let engine = TextLayoutEngine::new();
        let style = style();

        // Sanity: 60 spaceless glyphs (length is load-bearing for the
        // "much wider than NARROW" claim below).
        assert_eq!(
            LONGWORD.chars().count(),
            60,
            "LONGWORD must be 60 chars; got {}",
            LONGWORD.chars().count()
        );

        // (1) NO mid-word wrap: a spaceless word at a narrow finite
        //     width stays on exactly ONE line. Skia does not break
        //     inside a word and v0.1 ships no hyphenation.
        let para = engine.layout(LONGWORD, &style, NARROW, openapp_geo::LayoutDirection::Ltr);
        assert_eq!(
            para.line_count(),
            1,
            "unbreakable 60-char word at width={NARROW} must stay 1 line \
             (no mid-word break, no hyphenation in v0.1); got {} lines — \
             the shaper broke inside the word (NEW RED witness)",
            para.line_count()
        );

        // (2) The word CANNOT fit: its no-break lower bound
        //     (measure_intrinsic_min_width = the widest word width)
        //     EXCEEDS the narrow budget, so the paragraph overflows
        //     rather than wrapping. This is the real observable that
        //     would fail if the shaper started honoring the budget by
        //     breaking the word.
        let min_w = engine.measure_intrinsic_min_width(LONGWORD, &style);
        assert!(
            min_w > NARROW,
            "no-break min intrinsic width {min_w} must EXCEED the narrow \
             layout budget {NARROW} (the unbreakable word overflows); if \
             min_w <= NARROW the word would fit and this case is not \
             actually narrow"
        );

        // (3) Corroborating structure: a single spaceless run has NO
        //     inter-word break opportunity, so its narrowest-possible
        //     width (min) and widest-natural width (max) must coincide
        //     (within Skia rounding). This pins that there is exactly
        //     ONE indivisible run.
        let max_w = engine.measure_intrinsic_max_width(LONGWORD, &style);
        let diff = (min_w - max_w).abs();
        assert!(
            diff <= 0.5,
            "for a spaceless word min_intrinsic_width {min_w} must equal \
             max_intrinsic_width {max_w} (no inter-word break -> single \
             indivisible run); diff {diff} > 0.5 implies the shaper found \
             an internal break opportunity (NEW RED witness)"
        );

        // (4) The overflow is genuinely SUBSTANTIAL (not a 1px rounding
        //     overshoot): a 60-glyph run is many times the 40px budget.
        assert!(
            max_w > NARROW * 4.0,
            "60-glyph run natural width {max_w} should be much wider than \
             4x the narrow budget ({}); a near-budget width would mean the \
             run is not actually unbreakably-too-wide",
            NARROW * 4.0
        );
    }
}
