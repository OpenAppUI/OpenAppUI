//! Phase 4.13 probe T3 — the TEXT SHAPING ORACLE (intended GREEN).
//!
//! SEAM: `TextLayoutEngine::layout(s, &style, width).intrinsic_size()`
//! (openapp-text `layout.rs` -> `paragraph.rs`).
//!
//! This probe pins the GROUND TRUTH the rest of the Phase-4.13 suite
//! relies on: Skia's textlayout shaping is the *oracle* — it has NO
//! defect. Given a single short line shaped at `f32::INFINITY` (no
//! wrapping), the reported `intrinsic_size().height` is ~one line of
//! the requested `font_size`. Everything downstream (Taffy measure,
//! the flex shrink/constrain path, paint) must *preserve* this height;
//! when it does not, that is a downstream defect — never a shaping
//! defect.
//!
//! Two observable assertions, both at the real measured `Size`:
//!   1. ONE-LINE HEIGHT: at INFINITY width a single short word reports
//!      a height inside a tight `[font_size .. font_size * LINE_GAP]`
//!      band (real font line-height adds leading above the em box).
//!   2. WIDTH-REFLOW MONOTONICITY: narrowing the layout width can only
//!      ADD lines, so `height(narrow) >= height(infinite)` for a
//!      multi-word string that is forced to wrap when narrow.
//!
//! Both read the genuine downstream observable — the measured
//! `Size.height` returned by `intrinsic_size()` — not a proxy.
//!
//! Status: GREEN (the oracle is correct today and must stay correct).

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// A plain black style at the given size.
    fn style_at(font_size: f32) -> TextStyle {
        TextStyle::plain(font_size, Color::rgb(0, 0, 0))
    }

    /// Real fonts add leading above the em box, so the single-line
    /// height is `font_size` times some modest line-height factor.
    /// `2.0` is a generous ceiling that no sane default font exceeds
    /// for one line — wide enough to be font-portable, tight enough
    /// that a *collapsed* height (0 / 1 / 4px) cannot sneak through.
    const SINGLE_LINE_HEIGHT_CEILING: f32 = 2.0;

    #[test]
    fn shaping_oracle_one_line_height_is_about_font_size() {
        let engine = TextLayoutEngine::new();

        // A handful of representative sizes; the band must hold at
        // each. A single short word at INFINITY width is guaranteed to
        // stay on ONE line, so the height is exactly one line tall.
        for &font_size in &[12.0_f32, 14.0, 16.0, 24.0, 48.0] {
            let style = style_at(font_size);
            let h = engine
                .layout(
                    "Probe",
                    &style,
                    f32::INFINITY,
                    openapp_geo::LayoutDirection::Ltr,
                )
                .intrinsic_size()
                .height;

            // Lower bound: a single line cannot be shorter than the
            // em box. This is the band-aid-immune floor that a
            // *collapsed* line height (Defect A's 0/1/4px crush, were
            // it to reach the shaper) would violate.
            assert!(
                h >= font_size,
                "one-line height must be >= font_size; \
                 got height={h} for font_size={font_size}"
            );

            // Upper bound: still ONE line, not two. Catches a runaway
            // line-height or an accidental second line.
            assert!(
                h <= font_size * SINGLE_LINE_HEIGHT_CEILING,
                "one-line height must be <= font_size * {SINGLE_LINE_HEIGHT_CEILING}; \
                 got height={h} for font_size={font_size}"
            );
        }
    }

    #[test]
    fn shaping_oracle_narrower_width_never_shrinks_height() {
        let engine = TextLayoutEngine::new();
        let style = style_at(16.0);

        // Several short words so a narrow width is forced to wrap onto
        // multiple lines while INFINITY fits them all on one line.
        let text = "alpha beta gamma delta epsilon zeta eta theta";

        let infinite = engine
            .layout(
                text,
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .height;

        // Sanity: the infinite-width single line is itself a real,
        // non-collapsed height (anchors the monotonicity claim to a
        // genuine observable rather than 0-vs-0).
        assert!(
            infinite >= style.font_size,
            "infinite-width single-line height must be >= font_size; \
             got {infinite}"
        );

        // Reflow is monotone: at each *narrower* width the shaper can
        // only ADD line breaks, never remove them, so the measured
        // height never drops below the infinite-width height.
        let narrow_para = engine.layout(text, &style, 60.0, openapp_geo::LayoutDirection::Ltr);
        let narrow = narrow_para.intrinsic_size().height;

        // The narrow width must genuinely wrap (otherwise the
        // monotonicity check is vacuous) — pin the multi-line shape
        // at the real line-count observable.
        assert!(
            narrow_para.line_count() >= 2,
            "width=60 must force the string to wrap (>= 2 lines); \
             got {} lines",
            narrow_para.line_count()
        );

        assert!(
            narrow >= infinite,
            "narrower width must not shrink height (reflow is monotone): \
             narrow_height={narrow} < infinite_height={infinite}"
        );

        // And a wrapped paragraph is strictly TALLER than one line —
        // its height is at least two single-line heights, confirming
        // the added lines are reflected in the measured Size.
        assert!(
            narrow >= infinite * 2.0,
            "a >=2-line wrapped paragraph must be at least 2x the \
             single-line height; narrow={narrow} infinite={infinite}"
        );
    }
}
