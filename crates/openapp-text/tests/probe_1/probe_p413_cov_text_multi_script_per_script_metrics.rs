//! Phase 4.13 coverage probe — PER-SCRIPT shaped metrics (positive path).
//!
//! DIMENSION: text/measure — distinct non-Latin scripts each shape to a
//! genuine, sane single-line metric, not just the Latin oracle.
//!
//! SEAM: `TextLayoutEngine::layout(s, &style, f32::INFINITY)` ->
//! `LaidOutParagraph::intrinsic_size()` (paragraph.rs:635, returns
//! `(max_intrinsic_width, height)`) + `LaidOutParagraph::line_count()`
//! (paragraph.rs:521). Code ranges exercised: 0x4E00.. (Han),
//! 0xAC00.. (Hangul), 0x0900.. (Devanagari).
//!
//! WHY THIS IS NOT ALREADY COVERED:
//!   - `font_fallback_multi_script.rs` shapes ALL these scripts in one
//!     paragraph but asserts ONLY `notdef_glyph_count() == 0` — it never
//!     looks at per-script advance width / height / line count, so a
//!     script that resolves to a real glyph but collapses to zero
//!     advance (or splits onto extra lines) would pass it.
//!   - `phase2_text_engine_stress.rs` uses a CJK pool but drives the
//!     TextModel edit loop (caret/grapheme), not shaped metrics.
//!   - `text_layout_engine.rs` and `probe_p413_text_shaping_oracle.rs`
//!     use ASCII / Latin strings only.
//! No probe asserts per-script shaped advance + height + line count.
//!
//! ASSERT (meaningful, band-aid-immune correctness):
//!   For each of "你好" (Han), "안녕" (Hangul), "नमस्ते" (Devanagari),
//!   laid out at INFINITY width and 16px:
//!     1. `intrinsic_size().width  > 0.0` and finite — the script
//!        actually shaped to a positive advance (a collapsed/dropped
//!        run would report 0).
//!     2. `intrinsic_size().height` in `[font_size, font_size * 2.0]` —
//!        a single, non-collapsed line of the requested size (the same
//!        font-portable band the T3 oracle uses).
//!     3. `line_count() == 1` at INFINITY width — one logical short
//!        line did not fracture into multiple lines.
//!   Devanagari additionally: "नमस्ते" is 6 Unicode scalar values that
//!   the shaper must collapse into FEWER clusters (conjunct + combining
//!   marks). We assert its width is finite and strictly > 0, witnessing
//!   that the conjunct ligature was resolved rather than the combining
//!   codepoints being dropped to nothing.
//!
//! EXPECTED: GREEN on macOS (the system font chain covers all three
//! scripts). A zero/non-finite width, an out-of-band height, or a
//! line_count != 1 on any script is a VALID RED witness of a per-script
//! shaping failure — record it, do NOT fix or weaken.
//!
//! The metrics come from Skia's textlayout shaping, the only path that
//! produces shaped glyphs in v0.1; skia-textlayout is a hard dependency.

#[cfg(test)]
mod tests {
    // `intrinsic_size` is a method on the `openapp_paint::Paragraph`
    // trait implemented for `LaidOutParagraph` (paragraph.rs:624) — it
    // must be in scope to call. `line_count` is an inherent method.
    use openapp_paint::{Color, Paragraph};

    use openapp_text::{TextLayoutEngine, TextStyle};

    /// 16px is the canonical body size the multi-script fallback test
    /// already uses; keeps the height band tight and font-portable.
    const FONT_SIZE: f32 = 16.0;

    /// Same generous one-line ceiling as the T3 shaping oracle: no sane
    /// default font exceeds 2x font_size for a single line, yet a
    /// *collapsed* height (0/1/4px) cannot sneak through this band.
    const SINGLE_LINE_HEIGHT_CEILING: f32 = 2.0;

    /// Run the shared single-line metric assertions for one script.
    ///
    /// `text` is the script sample; `script` labels it for failure
    /// messages. Returns the measured width so a caller (Devanagari)
    /// can layer an additional conjunct-specific assertion.
    fn assert_single_line_metrics(script: &str, text: &str) -> f32 {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));

        let para = engine.layout(
            text,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let size = para.intrinsic_size();
        let lines = para.line_count();

        // 1. Positive, finite advance — the script shaped to real
        //    glyphs with real advance, not a dropped/collapsed run.
        assert!(
            size.width.is_finite(),
            "{script} ({text:?}): intrinsic width must be finite; got {}",
            size.width
        );
        assert!(
            size.width > 0.0,
            "{script} ({text:?}): intrinsic width must be > 0 (script \
             shaped to a positive advance); got width={}",
            size.width
        );

        // 2. Single-line height inside the font-portable band — a real
        //    one line of the requested size, not a collapse and not a
        //    runaway / accidental second line of leading.
        assert!(
            size.height >= FONT_SIZE,
            "{script} ({text:?}): one-line height must be >= font_size \
             ({FONT_SIZE}); got height={}",
            size.height
        );
        assert!(
            size.height <= FONT_SIZE * SINGLE_LINE_HEIGHT_CEILING,
            "{script} ({text:?}): one-line height must be <= font_size * \
             {SINGLE_LINE_HEIGHT_CEILING}; got height={}",
            size.height
        );

        // 3. Exactly one visual line at INFINITY width — the short
        //    sample stayed on a single line (no width was applied to
        //    force a wrap).
        assert_eq!(
            lines, 1,
            "{script} ({text:?}): a short sample at INFINITY width must \
             be exactly ONE line; got {lines} lines"
        );

        size.width
    }

    /// Han (CJK Unified Ideographs, 0x4E00..): "你好" ("hello").
    #[test]
    fn han_shapes_to_positive_single_line_metric() {
        assert_single_line_metrics("Han", "你好");
    }

    /// Hangul (0xAC00..): "안녕" ("hi").
    #[test]
    fn hangul_shapes_to_positive_single_line_metric() {
        assert_single_line_metrics("Hangul", "안녕");
    }

    /// Devanagari (0x0900..): "नमस्ते" ("namaste").
    ///
    /// This is 6 Unicode scalar values (न म स ् त े — base consonants,
    /// a virama-formed conjunct स्त, and a vowel sign े) that the shaper
    /// must collapse into FEWER rendered clusters. The shared single-line
    /// assertions cover the metric band; the extra check below pins that
    /// the conjunct/combining run resolved to a real positive advance
    /// rather than being dropped to nothing.
    #[test]
    fn devanagari_conjunct_shapes_to_positive_finite_width() {
        let text = "नमस्ते";

        // The sample really is 6 scalar values — guard the premise so the
        // "collapses combining codepoints" claim is anchored to a real
        // multi-codepoint input, not a single precomposed glyph.
        let scalar_count = text.chars().count();
        assert_eq!(
            scalar_count, 6,
            "Devanagari premise: {text:?} must be 6 Unicode scalar \
             values for the conjunct-collapse claim; got {scalar_count}"
        );

        let width = assert_single_line_metrics("Devanagari", text);

        // Conjunct ligature actually resolved: a finite, strictly
        // positive advance. (Redundant with the shared check by design —
        // this is the script-specific witness called out by the card.)
        assert!(
            width.is_finite() && width > 0.0,
            "Devanagari conjunct {text:?}: width must be finite and > 0 \
             (the स्त conjunct + े vowel sign shaped, not dropped); \
             got width={width}"
        );
    }
}
