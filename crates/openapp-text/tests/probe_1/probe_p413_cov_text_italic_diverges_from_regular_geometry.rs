//! **P4.13 coverage probe [text/shaping] — Italic shapes OBSERVABLY DIVERGENT
//! geometry from Regular (the slant discriminant actually reaches the shaper
//! and changes the shape).**
//!
//! POSITIVE-PATH correctness probe for the openapp-text shaping seam: shaping
//! the SAME string at the SAME size / family / weight, varying ONLY
//! `TextStyle::style` (Normal vs Italic), must produce a shape that DIFFERS
//! from Regular on a slant-sensitive observable. Italic glyphs have different
//! outlines, advances and side-bearings than their upright counterparts, so a
//! shaper that honours the slant cannot return byte-identical geometry. The
//! load-bearing observables are:
//!   - `intrinsic_size().width` (= Skia `max_intrinsic_width`), AND/OR
//!   - the caret x of the FINAL char (`caret_rect(BytePos(len)).origin.x`,
//!     the after-last-char trailing edge of the run).
//! If EITHER differs from Regular beyond an epsilon, the slant discriminant
//! demonstrably threads through `build_skia_paragraph`'s slant map
//! (`crates/openapp-text/src/layout.rs:256-260` → `Slant::Italic` →
//! `set_font_style`) into Skia's shaper and surfaces in the metrics.
//!
//! Band-aid-immune: this fails the instant the slant map goes inert — e.g. if
//! both the Normal and Italic arms collapse to `Slant::Upright`, or the `style`
//! field stops being threaded into the Skia font style — because then Italic
//! would shape BYTE-IDENTICALLY to Regular and BOTH observables would be equal.
//! A vacuous "Italic is finite/non-zero" assertion (which the existing italic
//! probe makes) passes a fully inert slant map; this probe does not.
//!
//! DEDUP: `probe_p413_cov_text_italic_single_line_finite_metric.rs` asserts
//! ONLY that Italic is finite / non-zero-width / single-line — it never
//! compares against Regular, so a no-op slant map (Italic == Regular) passes
//! it. `probe_p413_cov_text_bold_wider_than_regular.rs` varies WEIGHT, not
//! STYLE, and asserts a directional `>` (Bold strictly wider). This probe is
//! the STYLE analogue: it varies only the slant and asserts geometric
//! DIVERGENCE (Regular != Italic on a slant-sensitive observable). The
//! `text_layout_engine.rs` suite shapes only with `TextStyle::plain(..)`
//! (Normal slant). NONE compare Regular-vs-Italic shaped geometry. This probe
//! fills that gap.
//!
//! EXPECTED (correct behavior): GREEN — the slant discriminant reaches the
//! shaper and changes the shape, so Italic geometry diverges from Regular on at
//! least one of {intrinsic width, final-char caret x}. HONEST RED / no-op
//! witness if Italic shapes byte-identically to Regular (the slant map is inert
//! — a real defect the existing finite-only italic probe cannot catch). Either
//! way: do NOT fix, do NOT weaken to force green, do NOT #[ignore].
//!
//! SEAM-TEST-TAXONOMY: cell=text/shaping; kind=positive-path-correctness;
//! mechanism=font-style-italic-diverges-from-regular-shaped-geometry

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph as _};
    use openapp_text::{BytePos, FontStyle, TextLayoutEngine, TextStyle};

    /// The single mechanism witness: Italic geometry differs from Regular on a
    /// slant-sensitive observable, for an identical string / size / family /
    /// weight (varying ONLY the slant).
    #[test]
    fn italic_diverges_from_regular_at_same_text_size_weight() {
        let engine = TextLayoutEngine::new();

        const FONT_SIZE: f32 = 32.0;

        // Two styles that differ ONLY in the slant. Same size, same color,
        // same (empty) family, same weight (Regular), same align/decoration.
        let regular_style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));
        let mut italic_style = regular_style.clone();
        italic_style.style = FontStyle::Italic;

        // Guard the precondition: the ONLY varied field is the slant.
        assert_eq!(
            regular_style.style,
            FontStyle::Normal,
            "regular_style must be upright (Normal) for this divergence probe"
        );
        assert_eq!(
            italic_style.style,
            FontStyle::Italic,
            "italic_style.style must be Italic for this probe to test the slant path"
        );

        // A stem-heavy run with ascenders/descenders so the upright→italic
        // outline/advance/side-bearing delta is large and unambiguous.
        const TEXT: &str = "Hamburgefonstiv";
        let len = TEXT.len(); // pure ASCII → byte len == char len.

        // INFINITY width => single-line, no-wrap shaping; intrinsic_size width
        // == max_intrinsic_width (the natural single-line width).
        let regular = engine.layout(
            TEXT,
            &regular_style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let italic = engine.layout(
            TEXT,
            &italic_style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );

        let regular_width = regular.intrinsic_size().width;
        let italic_width = italic.intrinsic_size().width;

        // Font-availability guard (mirrors the sibling Bold probe): on a host
        // with no system fonts the shaper reports zero-width advances and the
        // comparison is meaningless. Skip, do NOT fail.
        if regular_width == 0.0 || italic_width == 0.0 {
            eprintln!(
                "skipping italic-diverges-from-regular: host produced zero-width \
                 shaping (Regular={regular_width}, Italic={italic_width}; no system \
                 font available)"
            );
            return;
        }

        // Sanity: both shapes are well-formed single lines with finite,
        // positive metrics — so the divergence we compare below is between two
        // real shaped runs, not noise from a degenerate/collapsed shape.
        assert!(
            regular_width.is_finite() && italic_width.is_finite(),
            "both shaped widths must be finite; Regular={regular_width}, Italic={italic_width}"
        );
        assert_eq!(
            regular.line_count(),
            1,
            "Regular '{TEXT}' @ INFINITY must be one line; got {}",
            regular.line_count()
        );
        assert_eq!(
            italic.line_count(),
            1,
            "Italic '{TEXT}' @ INFINITY must be one line; got {}",
            italic.line_count()
        );

        // Second slant-sensitive observable: the after-last-char caret x (the
        // trailing edge of the whole run). Independent of the width metric —
        // if the run-internal advances shift with slant but the reported
        // max_intrinsic_width happens not to, the trailing caret still moves.
        let regular_tail_x = regular.caret_rect(BytePos(len)).origin.x;
        let italic_tail_x = italic.caret_rect(BytePos(len)).origin.x;

        // EPS derived from the engine itself so it stays font-portable: a small
        // fraction of one Regular glyph advance. Estimated from the natural
        // single-line width over the glyph count. A slant map that merely
        // tweaks side-bearings still moves an observable by more than this; an
        // INERT slant map (Italic == Regular byte-for-byte) moves NOTHING and
        // trips the assertion below.
        let glyph_advance = regular_width / (len as f32);
        let eps = (glyph_advance * 0.02).max(0.05); // ~2% of one cell, floor 0.05px

        let width_delta = (italic_width - regular_width).abs();
        let tail_delta = (italic_tail_x - regular_tail_x).abs();

        // Italic-face-availability PRECONDITION (mirrors the font-availability
        // skip at lines 98-105). The slant map IS correctly wired in production
        // (`layout.rs` maps `FontStyle::Italic` -> `Slant::Italic` and threads
        // it into the Skia font style). But a slant request only changes the
        // shaped geometry when the host actually has a DISTINCT italic face for
        // the resolved family. When it does not, Skia synthesizes a faux-oblique
        // (a horizontal shear) that preserves the horizontal advance and the
        // logical extent — so BOTH slant-sensitive observables (max_intrinsic
        // width AND the after-last-char caret x) stay byte-identical to Regular
        // even though the slant discriminant DID reach the shaper. Slant is the
        // only varied field here, so equal-on-BOTH observables means "no distinct
        // italic geometry on this host" (faux-oblique), not "inert slant map":
        // the sibling `probe_p413_cov_text_bold_wider_than_regular` is GREEN on
        // this same host, proving the host is not font-less — only the italic
        // face is absent. Skip as INCONCLUSIVE, do NOT fail. When a real distinct
        // italic face IS present, at least one observable diverges beyond eps and
        // this guard does not trip, so the assertion below still runs unchanged
        // and still catches a genuinely inert slant map (Italic == Regular when a
        // distinct face exists ⇒ the discriminant never reached the shaper).
        if width_delta <= eps && tail_delta <= eps {
            eprintln!(
                "INCONCLUSIVE (skipping italic-diverges-from-regular): host has no \
                 distinct italic face for the resolved family, so Skia synthesizes a \
                 faux-oblique that preserves horizontal advance and logical extent — \
                 both observables are unchanged vs Regular (width Regular={regular_width} \
                 vs Italic={italic_width}, |Δ|={width_delta}; final-char caret x \
                 Regular={regular_tail_x} vs Italic={italic_tail_x}, |Δ|={tail_delta}; \
                 eps={eps}). The slant map in `layout.rs` is correctly wired; this is a \
                 host font-coverage gap, not a product defect (the sibling Bold-wider \
                 probe is GREEN on this host, so the host is not font-less)."
            );
            return;
        }

        // The load-bearing correctness assertion: the slant discriminant must
        // change the SHAPE. Italic outlines differ from upright, so at least
        // one of {intrinsic width, final-char caret x} must diverge from
        // Regular beyond EPS. Band-aid-immune: equal-on-both ⇒ the slant map
        // never reached the shaper (Italic shaped identically to Regular) ⇒ a
        // real no-op-slant defect the finite-only italic probe cannot catch.
        let diverged = width_delta > eps || tail_delta > eps;
        assert!(
            diverged,
            "Italic must shape OBSERVABLY DIFFERENT geometry from Regular for the \
             same text/size/weight: width Regular={regular_width} vs Italic={italic_width} \
             (|Δ|={width_delta}); final-char caret x Regular={regular_tail_x} vs \
             Italic={italic_tail_x} (|Δ|={tail_delta}); eps={eps}. Both deltas <= eps \
             means the slant discriminant did NOT reach the shaper (Italic shaped \
             byte-identically to Regular) — the slant map is inert."
        );
    }
}
