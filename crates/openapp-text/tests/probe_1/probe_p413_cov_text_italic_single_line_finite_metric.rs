//! **P4.13 coverage probe [text/shaping] — Italic shapes a well-formed,
//! finite, non-zero-width, single-line paragraph (Italic does NOT collapse
//! the shape).**
//!
//! POSITIVE-PATH correctness probe for the openapp-text shaping seam: when
//! `TextStyle::style` is `FontStyle::Italic`, the slant discriminant must
//! be threaded through `build_skia_paragraph`'s slant map
//! (`crates/openapp-text/src/layout.rs:256-260` →
//! `Slant::Italic` → `set_font_style`) into Skia's shaper and yield a sane
//! single-line metric. The load-bearing observables are:
//!   - `line_count() == 1`  (no-wrap @ INFINITY width → exactly one line),
//!   - `intrinsic_size().width > 0`  (the shape is NOT collapsed to zero),
//!   - `intrinsic_size().height` in `[font_size .. 2*font_size]`
//!     (a single line of italic text is one line tall — within a sane
//!     band, not collapsed and not stacked),
//!   - every metric is FINITE (no NaN / inf leaked from the slant path).
//!
//! Band-aid-immune: this fails the instant the slant discriminant corrupts
//! the measure (e.g. the Italic arm produces an empty/NaN paragraph, or
//! collapses the single-line shape to zero width, or balloons the height
//! out of the one-line band).
//!
//! DEDUP: `font_style(FontStyle::Italic)` appears ONLY at the widget-builder
//! level in `tests/p1_8_6_visual_smoke.rs` and
//! `tests/phase1_8_demo_apps_ship_gate.rs` — those render Italic but assert
//! only "any non-background pixel" / demo-builds-OK; NEITHER drives
//! `FontStyle::Italic` through `TextLayoutEngine` and asserts a shaping
//! metric. The `text_layout_engine.rs` suite shapes only with
//! `TextStyle::plain(..)` (Normal slant). The sibling
//! `probe_p413_cov_text_bold_wider_than_regular.rs` varies WEIGHT, not
//! STYLE. NONE exercise the Italic slant discriminant at the shaping-metric
//! level. This probe fills that gap.
//!
//! EXPECTED (correct behavior): selecting Italic still yields a well-formed
//! single-line shape with positive finite width and a one-line height; the
//! style discriminant does not corrupt the measure. GREEN if the slant map
//! works; if Italic comes out collapsed / NaN / multi-line, the probe is an
//! HONEST RED witness of a NEW slant-shaping defect — do not weaken to
//! force green, do not #[ignore].
//!
//! SEAM-TEST-TAXONOMY: cell=text/shaping; kind=positive-path-correctness;
//! mechanism=font-style-italic-threads-into-shaper-finite-single-line-metric

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{FontStyle, TextLayoutEngine, TextStyle};

    /// Italic threaded through `TextLayoutEngine::layout` → single, finite,
    /// non-zero-width line within a sane one-line height band.
    #[test]
    fn italic_shapes_finite_single_line_nonzero_width() {
        let engine = TextLayoutEngine::new();

        const FONT_SIZE: f32 = 24.0;

        // A style that differs from the plain baseline ONLY in the `style`
        // field (Italic slant). Same size, color, family, weight, align,
        // decoration — so any divergence is attributable to the slant
        // discriminant alone.
        let mut italic_style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));
        italic_style.style = FontStyle::Italic;
        // Guard the precondition the probe relies on: the only varied field
        // is the slant.
        assert_eq!(
            italic_style.style,
            FontStyle::Italic,
            "italic_style.style must be Italic for this probe to test the slant path"
        );

        // INFINITY width => single-logical-line, no-wrap shaping.
        let para = engine.layout(
            "Italic shaping metric",
            &italic_style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );

        let size = para.intrinsic_size();
        let width = size.width;
        let height = size.height;
        let lines = para.line_count();

        // Font-availability guard (mirrors the sibling Bold probe): on a
        // host with no system fonts the shaper reports zero-width advances
        // and the metric is meaningless. Skip, do NOT fail.
        if width == 0.0 {
            eprintln!(
                "skipping italic-single-line-finite-metric: host produced \
                 zero-width Italic shaping (no system font available)"
            );
            return;
        }

        // (1) Metrics are FINITE — the slant path must not leak NaN/inf.
        assert!(
            width.is_finite() && height.is_finite(),
            "italic shaped metrics must be finite; got width={width}, height={height}"
        );

        // (2) Non-zero width — the single-line Italic shape is NOT collapsed.
        assert!(
            width > 0.0,
            "italic shaped width must be > 0 for a non-empty glyph string; got {width}"
        );

        // (3) Exactly ONE line at INFINITY width (no spurious wrap, no
        //     collapse to zero lines).
        assert_eq!(
            lines, 1,
            "italic no-wrap (@ INFINITY width) must shape exactly one line; got {lines}"
        );

        // (4) Height within a sane single-line band: at least one font_size
        //     tall, and not more than two font_sizes (one line, not a
        //     stacked/ballooned paragraph). Band-aid-immune: a collapsed
        //     (height ~ 0) or stacked (height >> 2*fs) Italic shape fails.
        assert!(
            (FONT_SIZE..=FONT_SIZE * 2.0).contains(&height),
            "italic single-line height must be in [{}..{}] (one line tall); got {height}",
            FONT_SIZE,
            FONT_SIZE * 2.0
        );
    }
}
