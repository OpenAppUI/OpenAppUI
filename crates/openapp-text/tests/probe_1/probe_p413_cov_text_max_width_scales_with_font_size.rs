//! **P4.13 coverage probe [text/shaping] — natural width scales UP with font_size.**
//!
//! POSITIVE-PATH correctness probe for the openapp-text measure seam
//! `TextLayoutEngine::measure_intrinsic_max_width`
//! (`crates/openapp-text/src/layout.rs:194`). For one identical glyph
//! string, a LARGER `TextStyle::font_size` must produce a strictly WIDER
//! natural single-line width: per-glyph advances scale with the em, so a
//! 48pt string is far wider than the same string at 12pt. This is the
//! single observable that proves `style.font_size` is actually threaded
//! through `build_skia_paragraph`'s `set_font_size`
//! (`crates/openapp-text/src/layout.rs:227`) into Skia's shaper and
//! surfaces in `max_intrinsic_width()` (the no-wrap natural width Taffy's
//! measure pass consumes as its upper bound).
//!
//! DEDUP: `probe_p413_text_shaping_oracle.rs` iterates `font_size` for
//! HEIGHT only (one-line height ~= font_size) — it never inspects WIDTH.
//! `probe_p413_cov_text_bold_wider_than_regular.rs` varies WEIGHT at a
//! fixed size (Bold > Regular width). `text_layout_engine.rs` exercises
//! min/max intrinsic width ONLY at a single fixed `TextStyle::plain(14)`.
//! NONE assert that the natural width grows as font_size grows. This
//! probe fills that gap on the `measure_intrinsic_max_width` seam itself.
//!
//! EXPECTED (correct behavior): width strictly increases with font_size,
//! and roughly proportionally to the em (48/12 = 4x advances), within a
//! generous tolerance band (shaping rounds, hinting/snapping perturbs the
//! exact ratio, so we only bound it loosely — strict-greater is the
//! load-bearing assertion).
//!
//! GREEN if the font_size field is threaded into the shaper; if the 48pt
//! width does NOT exceed the 12pt width, the probe is an HONEST RED
//! witness of a NEW shaping-size defect — do not weaken to force green.
//!
//! SEAM-TEST-TAXONOMY: cell=text/shaping; kind=positive-path-correctness;
//! mechanism=font-size-scales-natural-max-intrinsic-width

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// The single mechanism witness: `measure_intrinsic_max_width` at
    /// 48pt is strictly (and near-proportionally) wider than at 12pt for
    /// the same glyph string.
    #[test]
    fn max_intrinsic_width_scales_up_with_font_size() {
        let engine = TextLayoutEngine::new();

        // Two styles that differ ONLY in font_size. Same color, same
        // (empty) family, same weight/style/alignment.
        let style_small = TextStyle::plain(12.0, Color::rgb(0, 0, 0));
        let style_large = TextStyle::plain(48.0, Color::rgb(0, 0, 0));

        // Stem-heavy glyph string so advances are large and the
        // 12pt→48pt delta is unambiguous.
        let text = "Hamburgefonstiv";

        // The exact seam named by the card: the no-wrap natural width
        // Taffy's measure pass reads as its upper bound.
        let width_small = engine.measure_intrinsic_max_width(text, &style_small);
        let width_large = engine.measure_intrinsic_max_width(text, &style_large);

        // Font-availability guard: a host with no system fonts shapes
        // zero-width advances; the size comparison is meaningless there,
        // so skip (do NOT fail).
        if width_small == 0.0 {
            eprintln!(
                "skipping max-width-scales-with-font-size: host produced \
                 zero-width 12pt shaping (no system font available)"
            );
            return;
        }

        // Sanity: both widths are finite, real, positive shaped advances.
        assert!(
            width_small.is_finite() && width_large.is_finite(),
            "both widths must be finite; got 12pt={width_small}, 48pt={width_large}"
        );
        assert!(
            width_small > 0.0 && width_large > 0.0,
            "both 12pt ({width_small}) and 48pt ({width_large}) widths must be \
             > 0 for a non-empty glyph string"
        );

        // Load-bearing correctness assertion #1: a larger font is
        // STRICTLY wider. Band-aid-immune: fails the instant
        // `set_font_size` stops threading `style.font_size` into the
        // shaper (e.g. both calls shape at a fixed default size).
        assert!(
            width_large > width_small,
            "48pt natural width ({width_large}) must strictly exceed 12pt \
             ({width_small}) for the same string"
        );

        // Load-bearing correctness assertion #2: the growth is roughly
        // proportional to the em (48/12 = 4x). Shaping/hinting perturbs
        // the exact ratio, so bound it LOOSELY — but a real 4x scale
        // should land well inside [2.5x .. 5.5x]. This rejects a broken
        // path that merely nudges the width (e.g. only weight-coupled).
        let ratio = width_large / width_small;
        assert!(
            (2.5..=5.5).contains(&ratio),
            "48pt/12pt width ratio ({ratio}) should be near the em ratio 4.0 \
             (within [2.5, 5.5]); 12pt={width_small}, 48pt={width_large}"
        );
    }
}
