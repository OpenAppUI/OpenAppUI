//! **P4.13 coverage probe [text/shaping] — Bold shapes WIDER than Regular.**
//!
//! POSITIVE-PATH correctness probe for the openapp-text shaping seam:
//! given an identical glyph string / size / wrap width, a `Bold`
//! `FontWeight` must produce a strictly WIDER shaped paragraph than
//! `Regular` (heavier stems widen per-glyph advances). This is the
//! single observable that proves the `TextStyle::weight` field is
//! actually threaded through `build_skia_paragraph`'s weight map
//! (`crates/openapp-text/src/layout.rs:244-255`) into Skia's shaper and
//! surfaces in `LaidOutParagraph::intrinsic_size().width`
//! (= `max_intrinsic_width`, `paragraph.rs:635-642`).
//!
//! DEDUP: the existing `text_layout_engine.rs` suite exercises
//! layout / min-width / max-width ONLY with `TextStyle::plain(14, black)`
//! (its `style()` helper) — it never varies weight and never compares
//! Bold vs Regular width. `seam_p3_5_1_button_cross_label_length`
//! varies label *length* at a fixed weight. `p1_8_6_visual_smoke`
//! renders Bold but asserts only "any non-background pixel". NONE
//! assert that Bold is wider than Regular. This probe fills that gap.
//!
//! EXPECTED (correct behavior): Bold width strictly greater than
//! Regular width by a real margin. On this host (verified):
//! `Hamburgefonstiv`@32 → Regular 241.89, Bold 263.14 (+21.25px).
//!
//! GREEN if the weight map works; if Bold does NOT come out wider, the
//! probe is a HONEST RED witness of a NEW shaping-weight defect — do
//! not weaken to force green.
//!
//! SEAM-TEST-TAXONOMY: cell=text/shaping; kind=positive-path-correctness;
//! mechanism=font-weight-bold-widens-shaped-intrinsic-width-vs-regular

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{FontWeight, TextLayoutEngine, TextStyle};

    /// The single mechanism witness: Bold > Regular shaped width by a
    /// margin, for an identical glyph string / size / wrap width.
    #[test]
    fn bold_shapes_wider_than_regular_at_same_text_size_and_width() {
        let engine = TextLayoutEngine::new();

        // Two styles that differ ONLY in weight. Same size, same color,
        // same (empty) family, same alignment/decoration.
        let mut regular_style = TextStyle::plain(32.0, Color::rgb(0, 0, 0));
        regular_style.weight = FontWeight::Regular;
        let mut bold_style = regular_style.clone();
        bold_style.weight = FontWeight::Bold;

        // Glyph string chosen for stem-heavy ascenders/descenders so the
        // Regular→Bold advance delta is large and unambiguous.
        let text = "Hamburgefonstiv";

        // INFINITY width => single-line, no-wrap shaping; intrinsic_size
        // width == max_intrinsic_width (the natural single-line width).
        let regular_width = engine
            .layout(
                text,
                &regular_style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .width;
        let bold_width = engine
            .layout(
                text,
                &bold_style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .width;

        // Font-availability guard: on a host with no system fonts the
        // shaper reports zero-width advances; the Bold-vs-Regular
        // comparison is meaningless there, so skip (do NOT fail).
        if regular_width == 0.0 {
            eprintln!(
                "skipping bold-wider-than-regular: host produced zero-width \
                 Regular shaping (no system font available)"
            );
            return;
        }

        // Sanity: both widths are positive, real shaped advances.
        assert!(
            regular_width > 0.0 && bold_width > 0.0,
            "both Regular ({regular_width}) and Bold ({bold_width}) widths \
             must be > 0 for a non-empty glyph string"
        );

        // The load-bearing correctness assertion: heavier stems widen
        // advances, so the Bold paragraph must be STRICTLY wider — and
        // by a real margin (> 2px), not float noise. Band-aid-immune:
        // this fails the instant the weight map stops threading the
        // weight into the shaper (e.g. both arms map to NORMAL).
        let margin = bold_width - regular_width;
        assert!(
            margin > 2.0,
            "Bold shaped width ({bold_width}) must exceed Regular ({regular_width}) \
             by > 2px for the same text/size/width; got margin {margin}px"
        );
    }
}
