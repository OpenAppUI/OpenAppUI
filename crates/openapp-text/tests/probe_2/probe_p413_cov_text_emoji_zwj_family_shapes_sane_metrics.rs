//! Phase 4.13 COVERAGE probe [text/measure] — EMOJI shapes to SANE metrics.
//!
//! SEAM: `TextLayoutEngine::layout(s, &style, INF)` -> `paragraph.rs`
//! `intrinsic_size()` (max_intrinsic_width / height) + `line_count()`.
//! Emoji codepath: BMP-supplementary range 0x1F300..=0x1F9FF plus a
//! ZWJ (U+200D) family cluster
//! "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}".
//!
//! WHY THIS GAP IS REAL (DEDUP):
//! `font_fallback_multi_script.rs` puts emoji ("👋🌍") inside its big
//! multi-script string but asserts ONLY `notdef_glyph_count() == 0` —
//! it never reads the emoji's advance WIDTH or HEIGHT, so a
//! zero-advance / collapsed-height / multi-line-stacked emoji shape
//! would pass that test unnoticed. `grapheme.rs`'s
//! `emoji_zwj_family_is_one_cluster` asserts CURSOR boundaries at the
//! TextModel layer, not shaped metrics. No probe in the suite reads
//! the SHAPED metrics of an emoji. This probe fills exactly that gap.
//!
//! POSITIVE-PATH CORRECTNESS (meaningful, band-aid-immune):
//!   1. A single emoji "😀" at INFINITY width reports:
//!        - max_intrinsic_width > 0  (a real advance, not zero-width),
//!        - font_size <= height <= font_size * 2.0  (one-line band,
//!          the SAME convention the shaping ORACLE pins for Latin),
//!        - line_count() == 1  (one line, not stacked).
//!   2. A ZWJ family cluster (man+woman+girl+boy joined by U+200D) at
//!      INFINITY width stays:
//!        - line_count() == 1  (ONE visible cluster, NOT 7 codepoints
//!          stacked onto multiple lines),
//!        - max_intrinsic_width > 0  (a real advance for the cluster).
//!
//! The height band is anchored to the LATIN oracle's
//! `[font_size, font_size * 2.0]` convention (see
//! `probe_p413_text_shaping_oracle.rs`): emoji on a default macOS chain
//! resolves to Apple Color Emoji, which shapes one cluster ~one line
//! tall. A zero-width advance or a collapsed/runaway height or a
//! stacked multi-line cluster is a RED witness of an emoji shaping
//! defect — kept honest, not weakened.
//!
//! EXPECTED: GREEN if Apple Color Emoji resolves on the default chain.
//!
//! Shaped metrics come from the Skia textlayout path (matches the oracle
//! + multi-script tests); skia-textlayout is a hard dependency of the crate.

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// Same one-line ceiling convention as the shaping ORACLE: a single
    /// laid-out line cannot exceed `font_size * 2.0` for any sane font
    /// (incl. Apple Color Emoji), yet is comfortably above any
    /// *collapsed* (0 / 1 / 4px) height a defect would produce.
    const SINGLE_LINE_HEIGHT_CEILING: f32 = 2.0;

    /// Plain black style at the given size (mirrors the oracle).
    fn style_at(font_size: f32) -> TextStyle {
        TextStyle::plain(font_size, Color::rgb(0, 0, 0))
    }

    /// A single emoji (U+1F600 GRINNING FACE, inside 0x1F300..=0x1F9FF)
    /// shapes to a positive advance and a one-line height in the same
    /// band the Latin oracle reports — not a zero-width collapse and
    /// not a runaway multi-line height.
    #[test]
    fn single_emoji_shapes_to_positive_advance_and_one_line_height() {
        let engine = TextLayoutEngine::new();

        // Span the oracle's representative sizes so the band claim holds
        // across font sizes, not just one lucky point.
        for &font_size in &[16.0_f32, 24.0, 48.0] {
            let style = style_at(font_size);
            let para = engine.layout(
                "\u{1F600}",
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            );
            let size = para.intrinsic_size();

            // Positive advance: the emoji glyph occupies real horizontal
            // space. A zero (or negative) width is a RED collapse.
            assert!(
                size.width > 0.0,
                "single emoji must shape to a positive advance width; \
                 got width={} for font_size={font_size}",
                size.width
            );

            // One-line floor: a single cluster cannot be shorter than
            // the em box (the band-aid-immune collapse floor).
            assert!(
                size.height >= font_size,
                "single-emoji height must be >= font_size; \
                 got height={} for font_size={font_size}",
                size.height
            );

            // One-line ceiling: still ONE line, not an accidental second
            // line or a runaway emoji line-height.
            assert!(
                size.height <= font_size * SINGLE_LINE_HEIGHT_CEILING,
                "single-emoji height must be <= font_size * {SINGLE_LINE_HEIGHT_CEILING}; \
                 got height={} for font_size={font_size}",
                size.height
            );

            // Exactly one line — the structural confirmation that the
            // height band reflects a single laid-out line.
            assert_eq!(
                para.line_count(),
                1,
                "single emoji at INFINITY width must be ONE line; \
                 got {} lines for font_size={font_size}",
                para.line_count()
            );
        }
    }

    /// A ZWJ family cluster (man + woman + girl + boy joined by U+200D)
    /// stays ONE visible cluster on ONE line with a positive advance —
    /// NOT 7 codepoints stacked across multiple lines.
    #[test]
    fn zwj_family_cluster_stays_one_line_with_positive_advance() {
        let engine = TextLayoutEngine::new();
        let font_size = 24.0_f32;
        let style = style_at(font_size);

        // U+1F468 MAN, U+200D ZWJ, U+1F469 WOMAN, U+200D, U+1F467 GIRL,
        // U+200D, U+1F466 BOY — the canonical "family" ZWJ sequence.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";

        let para = engine.layout(
            family,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let size = para.intrinsic_size();

        // ONE line: the ZWJ sequence is a single grapheme cluster; the
        // shaper must keep it on one line, not stack the 7 codepoints.
        // (At INFINITY width there is no wrap pressure, so >1 line means
        // the cluster broke apart — a RED witness.)
        assert_eq!(
            para.line_count(),
            1,
            "ZWJ family cluster at INFINITY width must be ONE line \
             (one visible cluster, not 7 codepoints stacked); got {} lines",
            para.line_count()
        );

        // Positive advance for the cluster: it occupies real horizontal
        // space, not a zero-width collapse.
        assert!(
            size.width > 0.0,
            "ZWJ family cluster must shape to a positive advance width; \
             got width={}",
            size.width
        );

        // And its height is still a single-line height (same band) — a
        // one-line cluster cannot be taller than one line.
        assert!(
            size.height >= font_size && size.height <= font_size * SINGLE_LINE_HEIGHT_CEILING,
            "ZWJ family cluster height must stay in the one-line band \
             [{font_size}, {}]; got height={}",
            font_size * SINGLE_LINE_HEIGHT_CEILING,
            size.height
        );
    }
}
