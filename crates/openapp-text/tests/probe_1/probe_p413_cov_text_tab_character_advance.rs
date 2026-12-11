//! Phase 4.13 COVERAGE probe [text/shaping] — TAB character ('\t') handling.
//!
//! SEAM: intrinsic measurement and the plain/styled/fast paragraph builders.
//! Default tabs render as one space through Skia's paragraph option without
//! changing source indices; explicit tab grids retain their placeholder gaps.
//! The original no-missing-glyph witness exposed the font-dependent raw-tab
//! path on Linux. Unicode caret geometry and explicit-grid controls now pin
//! both the default fix and the independently configured stop behavior.
//!
//! WHY THIS GAP IS REAL (DEDUP):
//! A scan of every test in `crates/openapp-text/tests/` and the top-level
//! `tests/probe_p413_*` files finds ZERO that feeds a literal '\t' as
//! TEXT CONTENT into the shaper. The word "tab" appears only as a widget
//! identifier / English word ("establish", "TextLayoutEngine"), never as
//! the control character U+0009 in a shaped string. `grapheme.rs` and the
//! textmodel conformance tests never use '\t'. Trailing-whitespace and
//! whitespace-only probes use SPACE (U+0020), not TAB. Completely
//! uncovered.
//!
//! POSITIVE-PATH CORRECTNESS (meaningful, band-aid-immune):
//!   1. ADVANCE: an embedded tab adds horizontal width —
//!        max_intrinsic_width("a\tb")  >  max_intrinsic_width("ab").
//!      If the tab contributed zero advance these would be EQUAL; a real
//!      regression that dropped the tab would make this assertion FAIL.
//!   2. ONE LINE: "a\tb" at INFINITY width is a single line — the tab is
//!        a horizontal advance, NOT a line break (line_count() == 1).
//!   3. NO MISSING GLYPH: the tab does not shape to a `.notdef`
//!        (glyph-id-0) box — notdef_glyph_count() == 0. A tab rendered as
//!        a visible "missing glyph" tofu box is a RED witness of broken
//!        control-character handling.
//!
//! EXPECTED (correct behavior): GREEN if Skia advances for the tab
//! (`"a\tb"` wider than `"ab"`, one line, no .notdef). If the tab adds
//! ZERO advance, OR breaks to a second line, OR produces a `.notdef`
//! box, that is a RED witness of unspecified / broken tab handling — a
//! latent gap worth a committed probe either way. v0.1 may legitimately
//! leave tabs unspecified; the probe pins whatever the actual behavior
//! IS and keeps any RED honest (not weakened, not #[ignore]).
//!
//! Shaped metrics + .notdef detection come from the Skia textlayout path
//! (matches the oracle, multi-script, and emoji probes); skia-textlayout
//! is a hard dependency of the crate.

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// Plain black style at the given size (mirrors the oracle / emoji
    /// probes).
    fn style_at(font_size: f32) -> TextStyle {
        TextStyle::plain(font_size, Color::rgb(0, 0, 0))
    }

    /// An embedded tab between two glyphs produces a MEASURABLE positive
    /// horizontal advance: `"a\tb"` is strictly wider than `"ab"`.
    ///
    /// This is the band-aid-immune core: the difference is the tab's
    /// advance. A zero-advance (dropped) tab makes the two widths equal
    /// and FAILS — a RED witness. We span several font sizes so the
    /// claim is not one lucky measurement.
    #[test]
    fn tab_adds_horizontal_advance_over_adjacent_glyphs() {
        let engine = TextLayoutEngine::new();

        for &font_size in &[16.0_f32, 24.0, 48.0] {
            let style = style_at(font_size);

            let width_with_tab = engine.measure_intrinsic_max_width("a\tb", &style);
            let width_no_tab = engine.measure_intrinsic_max_width("ab", &style);

            // Sanity: the baseline "ab" must itself shape to a positive
            // width (otherwise the comparison is meaningless).
            assert!(
                width_no_tab > 0.0,
                "baseline \"ab\" must shape to a positive width; \
                 got {width_no_tab} for font_size={font_size}",
            );

            // The real observable: the tab widens the string. If a
            // regression dropped the tab's advance, this fails.
            assert!(
                width_with_tab > width_no_tab,
                "embedded tab must add horizontal advance: \
                 width(\"a\\tb\")={width_with_tab} must be > width(\"ab\")={width_no_tab} \
                 for font_size={font_size}",
            );
        }
    }

    /// `"a\tb"` at INFINITY width stays on ONE line — the tab is a
    /// horizontal advance, not a line break.
    #[test]
    fn tab_stays_on_one_line_at_infinity() {
        let engine = TextLayoutEngine::new();
        let style = style_at(24.0);

        let para = engine.layout(
            "a\tb",
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );

        assert_eq!(
            para.line_count(),
            1,
            "\"a\\tb\" at INFINITY width must be ONE line (tab is a \
             horizontal advance, not a line break); got {} lines",
            para.line_count(),
        );
    }

    /// The tab does NOT shape to a `.notdef` (glyph-id-0) "missing glyph"
    /// box. A tab rendered as tofu is a RED witness of broken
    /// control-character handling.
    ///
    /// Detection mirrors `font_fallback_multi_script.rs`:
    /// [`notdef_glyph_count`] walks Skia's shaped glyph stream and counts
    /// glyph-id-0 occurrences (`.notdef` per the OpenType spec).
    #[test]
    fn tab_does_not_produce_missing_glyph_box() {
        let engine = TextLayoutEngine::new();
        let style = style_at(24.0);

        let mut para = engine.layout(
            "a\tb",
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );

        assert_eq!(
            para.notdef_glyph_count(),
            0,
            "\"a\\tb\" must shape with ZERO .notdef glyphs (the tab must \
             not render as a missing-glyph box); got {} .notdef glyph(s)",
            para.notdef_glyph_count(),
        );
    }

    #[test]
    fn default_tabs_preserve_unicode_geometry_in_plain_styled_and_fast_paths() {
        use openapp_geo::LayoutDirection;
        use openapp_text::{BytePos, LaidOutParagraph, RichStyle, StyledString};
        let engine = TextLayoutEngine::new();
        let style = style_at(24.0);
        let text = "a\té\tz";
        let spaces = text.replace('\t', " ");
        let mut paths = [
            (
                engine.layout(text, &style, f32::INFINITY, LayoutDirection::Ltr),
                engine.layout(&spaces, &style, f32::INFINITY, LayoutDirection::Ltr),
            ),
            (
                engine.layout_styled(
                    &StyledString::with_text(text, RichStyle::plain()),
                    &style,
                    f32::INFINITY,
                    LayoutDirection::Ltr,
                ),
                engine.layout_styled(
                    &StyledString::with_text(&spaces, RichStyle::plain()),
                    &style,
                    f32::INFINITY,
                    LayoutDirection::Ltr,
                ),
            ),
            (
                LaidOutParagraph::from_simple_string(text, 24.0, style.color, LayoutDirection::Ltr),
                LaidOutParagraph::from_simple_string(
                    &spaces,
                    24.0,
                    style.color,
                    LayoutDirection::Ltr,
                ),
            ),
        ];
        for (paragraph, reference) in &mut paths {
            assert_eq!(paragraph.notdef_glyph_count(), 0);
            assert_eq!(
                paragraph.text_byte_len(),
                text.len(),
                "source byte indices survive tab shaping"
            );
            assert_eq!(paragraph.line_count(), 1);
            for byte in text
                .char_indices()
                .map(|(byte, _)| byte)
                .chain([text.len()])
            {
                let actual = paragraph.caret_rect(BytePos(byte));
                let expected = reference.caret_rect(BytePos(byte));
                assert!(
                    (actual.origin.x - expected.origin.x).abs() < 0.01,
                    "tab/source caret {byte}: {actual:?} != whitespace geometry {expected:?}"
                );
            }
        }
    }

    #[test]
    fn explicit_tab_stops_still_advance_beyond_default_whitespace() {
        let engine = TextLayoutEngine::new();
        let style = style_at(24.0);
        let mut paragraph = engine.layout_with_paragraph_options(
            "a\tz",
            &style,
            f32::INFINITY,
            openapp_text::ParagraphOptions::default().with_tab_width(Some(80.0)),
            openapp_geo::LayoutDirection::Ltr,
        );
        let default = engine.layout(
            "a\tz",
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert_eq!(paragraph.notdef_glyph_count(), 0);
        let stop = paragraph.caret_rect(openapp_text::BytePos(2)).origin.x;
        assert!(
            (stop - 80.0).abs() < 0.01,
            "configured tab grid survives: {stop}"
        );
        assert!(stop > default.caret_rect(openapp_text::BytePos(2)).origin.x);
    }
}
