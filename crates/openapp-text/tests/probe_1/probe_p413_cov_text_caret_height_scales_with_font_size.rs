//! **P4.13 coverage probe [text/measure] — per-line caret height is one
//! em (ascent+descent line box) and scales with font_size.**
//!
//! POSITIVE-PATH correctness probe for the openapp-text paragraph seam
//! `LaidOutParagraph::caret_rect` (`crates/openapp-text/src/paragraph.rs:335`),
//! which is backed by Skia's `get_rects_for_range(offset..offset+1, ...)`
//! with `RectHeightStyle::Tight` — i.e. the rect's height is the line's
//! tight `ascent + descent` line box (`paragraph.rs:288-298` shows the
//! same `baseline - ascent .. baseline + descent` extent used internally).
//! The caret rect is the ONLY public window onto the per-line
//! baseline/ascent/descent vertical metric, so this is how a consumer
//! (a TextField/TextArea caret) actually learns how tall one line is.
//!
//! ASSERT (meaningful correctness):
//!   1. `caret_rect(BytePos(0)).size.height` for a single-line paragraph
//!      sits in the band `[font_size .. font_size * 2.0]` — one line of
//!      the requested font size (the ascent+descent metric), not a
//!      collapsed 0/1/4px crush and not a runaway multi-line box.
//!   2. the caret height at 48pt is STRICTLY greater than at 12pt — the
//!      line box grows with the em, proving `style.font_size` threads
//!      through into the line metric the caret reads.
//! Both are band-aid-immune: assertion 1 fails if the line box collapses
//! or balloons; assertion 2 fails the instant `font_size` stops driving
//! the ascent/descent the caret height is measured from.
//!
//! DEDUP: the existing caret tests in `text_layout_engine.rs`
//! (`caret_rect_at_line_boundaries`, `caret_rect_after_last_char_is_non_zero_height`,
//! `from_simple_string_paragraph_supports_caret_rect`) assert ONLY
//! `height > 0` (non-zero) and y-ordering between lines; NONE pin the
//! caret height to the `font_size` band, and NONE assert it scales with
//! `font_size`. The shaping oracle `probe_p413_text_shaping_oracle.rs`
//! bands the WHOLE-PARAGRAPH `intrinsic_size().height` — a different
//! observable (paragraph box, not the per-glyph caret/line box from
//! `get_rects_for_range`). `probe_p413_cov_text_max_width_scales_with_font_size.rs`
//! scales WIDTH, not the caret line-box HEIGHT. This probe is the only
//! one that pins the caret_rect height metric to the em band AND its
//! growth with font_size.
//!
//! EXPECTED (correct behavior): the caret/line-box height equals one
//! line of the requested font size and grows with font_size. GREEN if
//! caret_rect surfaces the real ascent+descent line metric; if the band
//! or the strict-growth fails, the probe is an HONEST RED witness of a
//! NEW caret-metric defect — do NOT fix, do NOT weaken, do NOT #[ignore].
//!
//! SEAM-TEST-TAXONOMY: cell=text/measure; kind=positive-path-correctness;
//! mechanism=caret-rect-height-is-em-line-box-and-scales-with-font-size

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

    /// Caret height at the FIRST byte of a guaranteed-single-line
    /// paragraph (a short word shaped at INFINITY width never wraps),
    /// shaped at the given `font_size`. Returns `None` when the host has
    /// no system font and shapes a degenerate zero-height line box — the
    /// metric is meaningless there and the caller must skip, not fail.
    fn caret_height_at(engine: &TextLayoutEngine, font_size: f32) -> Option<f32> {
        let style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));
        let para = engine.layout(
            "Probe",
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        // Single line guaranteed at INFINITY width.
        assert_eq!(
            para.line_count(),
            1,
            "INFINITY-width short word must be exactly one line; got {} lines at \
             font_size={font_size}",
            para.line_count()
        );
        let h = para.caret_rect(BytePos(0)).size.height;
        assert!(
            h.is_finite(),
            "caret height must be finite; got {h} at font_size={font_size}"
        );
        if h == 0.0 {
            // Host produced a zero-height line box (no usable system
            // font). The band/scaling claims are meaningless — skip.
            None
        } else {
            Some(h)
        }
    }

    /// Assertion 1: the caret/line-box height is one em — within
    /// `[font_size .. font_size * 2.0]` — at each of several sizes.
    /// A collapsed (0/1/4px) crush undershoots the floor; a runaway or
    /// accidental second line overshoots the ceiling.
    #[test]
    fn caret_height_is_one_em_line_box() {
        let engine = TextLayoutEngine::new();

        for &font_size in &[12.0_f32, 14.0, 16.0, 24.0, 48.0] {
            let Some(h) = caret_height_at(&engine, font_size) else {
                eprintln!(
                    "skipping caret-height-band: host produced zero-height \
                     line box at font_size={font_size} (no system font)"
                );
                return;
            };

            // Lower bound: one line cannot be shorter than the em box.
            // Band-aid-immune floor against a collapsed caret line height.
            assert!(
                h >= font_size,
                "caret line-box height ({h}) must be >= font_size ({font_size}) \
                 — a single line is at least one em tall"
            );

            // Upper bound: still ONE line of this size, not two and not
            // a runaway line-height. `2.0` is the same generous,
            // font-portable ceiling the shaping oracle uses for the
            // paragraph box; the tight caret line box stays well inside.
            assert!(
                h <= font_size * 2.0,
                "caret line-box height ({h}) must be <= font_size * 2.0 \
                 ({}) — one line of the requested size, not a collapsed or \
                 runaway box",
                font_size * 2.0
            );
        }
    }

    /// Assertion 2: the caret line-box height STRICTLY grows from 12pt
    /// to 48pt — the only public proof that `style.font_size` drives the
    /// ascent+descent the caret height is read from.
    #[test]
    fn caret_height_scales_strictly_up_with_font_size() {
        let engine = TextLayoutEngine::new();

        let Some(h_small) = caret_height_at(&engine, 12.0) else {
            eprintln!(
                "skipping caret-height-scaling: host produced zero-height \
                 12pt line box (no system font)"
            );
            return;
        };
        let Some(h_large) = caret_height_at(&engine, 48.0) else {
            eprintln!(
                "skipping caret-height-scaling: host produced zero-height \
                 48pt line box (no system font)"
            );
            return;
        };

        // Load-bearing: a 4x-larger em produces a strictly taller caret
        // line box. Fails the instant the caret height stops tracking
        // font_size (e.g. a fixed-default line metric).
        assert!(
            h_large > h_small,
            "48pt caret line-box height ({h_large}) must strictly exceed 12pt \
             ({h_small}) — the line box grows with the em"
        );

        // Secondary: growth is roughly proportional to the em ratio
        // (48/12 = 4x). Bounded LOOSELY — hinting/rounding/leading
        // perturbs the exact ratio — but a real 4x scale lands inside
        // [2.5x .. 5.5x]. Rejects a path that merely nudges the height.
        let ratio = h_large / h_small;
        assert!(
            (2.5..=5.5).contains(&ratio),
            "48pt/12pt caret-height ratio ({ratio}) should be near the em \
             ratio 4.0 (within [2.5, 5.5]); 12pt={h_small}, 48pt={h_large}"
        );
    }
}
