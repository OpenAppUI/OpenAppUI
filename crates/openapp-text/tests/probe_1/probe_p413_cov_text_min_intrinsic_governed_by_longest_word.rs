//! Phase 4.13 COVERAGE probe [text/shaping] — `min_intrinsic_width`
//! is GOVERNED BY THE LONGEST WORD (the widest unbreakable token),
//! strictly less than the whole single-line width. POSITIVE-PATH /
//! CORRECTNESS probe.
//!
//! SEAM:
//!   - `TextLayoutEngine::measure_intrinsic_min_width(text, &style)`
//!     -> `paragraph.layout(0.0); paragraph.min_intrinsic_width()`
//!     (openapp-text `layout.rs:178`).
//!   - `TextLayoutEngine::measure_intrinsic_max_width(text, &style)`
//!     -> `paragraph.layout(INF); paragraph.max_intrinsic_width()`
//!     (openapp-text `layout.rs:194`).
//!
//! CONTRACT (the standard CSS/Skia min-content semantics being
//! pinned): for a MULTI-WORD string the narrowest the paragraph can be
//! without breaking *inside* a word is the width of its LONGEST single
//! word — every inter-word space is a legitimate break opportunity, so
//! the paragraph collapses to a column whose width is the widest token.
//! Concretely, for `"aa bbbbbbbb cc"` the longest word is `"bbbbbbbb"`:
//!
//!   1. `min_intrinsic_width("aa bbbbbbbb cc")`
//!        >= `max_intrinsic_width("bbbbbbbb")` - EPS
//!      (the multi-word min is at LEAST as wide as its widest word — it
//!      cannot be narrower than the narrowest indivisible token).
//!   2. `min_intrinsic_width("aa bbbbbbbb cc")`
//!        <  `max_intrinsic_width("aa bbbbbbbb cc")`
//!      (the min-content width is STRICTLY less than the full
//!      single-line width — wrapping at the spaces saves real width).
//!
//! Both observables are band-aid-immune: (1) would fail if the shaper
//! reported a min narrower than its widest word; (2) would fail if the
//! shaper refused to wrap at spaces (min == full width).
//!
//! WIDTH SANITY (CI guard): all four measured widths must be > 0; on a
//! font-less CI host that yields zero-advance glyphs we cannot
//! distinguish the cases, so we assert the API contract shape only and
//! return early. The longest word must also be strictly the widest
//! token (max("bbbbbbbb") > max("aa") and > max("cc")), else the
//! premise ("bbbbbbbb is the longest word") is not satisfied and the
//! probe is meaningless.
//!
//! BORDERLINE on exact equality: assertion (1) uses `>= max_long - EPS`
//! (bounds, NOT equality) per the spec's borderline note — Skia's
//! min-content for a multi-word run may round slightly below the
//! isolated word's max-content.
//!
//! DEDUP:
//!   - `text_layout_engine.rs::measure_intrinsic_min_width_is_at_most_max_width`
//!     only pins the GENERIC `min <= max` ordering on a multi-word
//!     string; it does NOT pin min to the longest-word lower bound.
//!   - `probe_p413_cov_text_unbreakable_word_narrow_no_wrap.rs` uses a
//!     SPACELESS word (NO inter-word break) and asserts min==max for
//!     that single indivisible run; it does NOT exercise the
//!     MULTI-WORD longest-word lower bound (where spaces ARE break
//!     opportunities), nor the `min < full` strict inequality.
//!   - The T3 oracle / `max_intrinsic_width_grows_with_length` cover
//!     max-content growth, not the min-content longest-word floor.
//!   NONE pin "multi-word min-content >= widest word, and < full line".
//!
//! Status: RED — NEW WITNESS (observed on this host's Skia build).
//! Empirically on this host (14pt): for `"aa bbbbbbbb cc"`
//!     min_intrinsic_width(full) = 7.79   (~ONE grapheme advance)
//!     max_intrinsic_width("bbbbbbbb") = 62.29
//!     max_intrinsic_width(full)       = 99.64
//! i.e. Skia's `Paragraph::min_intrinsic_width()` here reports a
//! SINGLE-GRAPHEME no-break floor (its break-ANYWHERE grapheme
//! fallback), NOT the CSS "longest word" min-content width. So
//! assertion (1) FAILS: 7.79 is NOT >= 62.29. (Assertion (2) holds:
//! 7.79 < 99.64.) This is the same behavioral fact the
//! `unbreakable_word_narrow_no_wrap` probe surfaced — Skia's
//! min-intrinsic on this build is one grapheme, not the widest word —
//! now pinned for the MULTI-WORD min-content contract the layout
//! crate's `MeasureFunc` relies on. Per Phase-4.13 rules the RED is
//! kept HONEST: the assertion is NOT weakened to force green, the
//! behavior is NOT fixed, the test is NOT `#[ignore]`d.

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// Plain black style at 14pt (same default as the engine suite).
    fn style() -> TextStyle {
        TextStyle::plain(14.0, Color::rgb(0, 0, 0))
    }

    /// Three space-separated ASCII words. `"bbbbbbbb"` (8 chars) is
    /// strictly the longest token vs `"aa"` / `"cc"` (2 chars each), so
    /// it governs the min-content width. ASCII repeats keep advances
    /// deterministic across host fonts.
    const FULL: &str = "aa bbbbbbbb cc";
    const LONGEST_WORD: &str = "bbbbbbbb";
    const SHORT_A: &str = "aa";
    const SHORT_C: &str = "cc";

    /// Skia min-content vs isolated word max-content can round slightly;
    /// allow half a logical pixel of slack on the >= bound.
    const EPS: f32 = 0.5;

    #[test]
    fn min_intrinsic_width_is_governed_by_longest_word_and_below_full_line() {
        let engine = TextLayoutEngine::new();
        let style = style();

        let min_full = engine.measure_intrinsic_min_width(FULL, &style);
        let max_full = engine.measure_intrinsic_max_width(FULL, &style);
        let max_longest = engine.measure_intrinsic_max_width(LONGEST_WORD, &style);
        let max_a = engine.measure_intrinsic_max_width(SHORT_A, &style);
        let max_c = engine.measure_intrinsic_max_width(SHORT_C, &style);

        // CI guard: a font-less host yields zero-advance glyphs, which
        // makes every width 0 and the case indistinguishable. In that
        // environment exercise the API contract shape only.
        if min_full <= 0.0 || max_full <= 0.0 || max_longest <= 0.0 {
            assert!(
                min_full >= 0.0 && max_full >= 0.0 && max_longest >= 0.0,
                "widths must be non-negative even on a font-less host; \
                 min_full={min_full} max_full={max_full} max_longest={max_longest}"
            );
            return;
        }

        // Premise: "bbbbbbbb" really is the widest token. If this fails
        // the chosen string does not exercise the longest-word floor.
        assert!(
            max_longest > max_a && max_longest > max_c,
            "premise broken: longest word max-content {max_longest} must \
             exceed both short words ({max_a}, {max_c}) — otherwise \
             \"{LONGEST_WORD}\" is not the governing token"
        );

        // (1) MAIN observable — min-content is governed by the LONGEST
        //     word: the multi-word min must be at LEAST as wide as the
        //     widest indivisible token (minus rounding slack). This is
        //     the CSS/Skia min-content contract the Taffy MeasureFunc
        //     consumes as the paragraph's lower width bound.
        assert!(
            min_full >= max_longest - EPS,
            "min_intrinsic_width(\"{FULL}\") = {min_full} must be >= the \
             longest word's max-content {max_longest} (minus {EPS} eps): \
             min-content cannot be narrower than the widest unbreakable \
             token. min_full < that bound means the shaper reports a \
             sub-word no-break floor (e.g. one grapheme) instead of the \
             longest-word width (NEW RED witness)."
        );

        // (2) MAIN observable — min-content is STRICTLY below the full
        //     single-line width: wrapping at the spaces genuinely saves
        //     width. Would fail if the shaper refused inter-word breaks.
        assert!(
            min_full < max_full,
            "min_intrinsic_width(\"{FULL}\") = {min_full} must be STRICTLY \
             less than max_intrinsic_width(\"{FULL}\") = {max_full}: the \
             min-content column (wrapped at spaces) is narrower than the \
             whole single-line run. min_full >= max_full means the shaper \
             found no inter-word break opportunity."
        );
    }
}
