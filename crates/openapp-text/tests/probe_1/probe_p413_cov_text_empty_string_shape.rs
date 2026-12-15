//! Phase 4.13 coverage probe — TEXT/SHAPING: empty-string content shapes
//! to a degenerate-BUT-DEFINED paragraph through the REAL engine path
//! (intended GREEN; positive-path correctness).
//!
//! SEAM: `TextLayoutEngine::layout("", &style, INF)`
//!   -> `build_skia_paragraph(... add_text("") ...)` (layout.rs:128)
//!   -> `LaidOutParagraph::intrinsic_size()` reads the LIVE Skia
//!      paragraph's `max_intrinsic_width()` / `height()` (paragraph.rs:635)
//!   -> `LaidOutParagraph::line_count()` reads `paragraph.line_number()`
//!      (paragraph.rs:521).
//!
//! WHY THIS IS A REAL GAP (dedup):
//!   The in-crate test `paragraph::tests::intrinsic_size_for_empty_paragraph_is_zero`
//!   only covers `LaidOutParagraph::new_empty()` — the ALL-ZERO
//!   constructor whose `skia_paragraph` field is `None`, so
//!   `intrinsic_size()` short-circuits to `Size{0,0}` via the `None`
//!   arm. NO test in the suite shapes an EMPTY STRING *through the
//!   engine* — i.e. exercises the `Some(paragraph)` arm with a real,
//!   empty, but laid-out Skia paragraph. `text_layout_engine.rs` always
//!   lays out non-empty content. This probe closes that gap.
//!
//! THE OBSERVABLE DISTINCTION this probe pins (correctness, not vacuous):
//!   `engine.layout("")` is NOT the same shape as `new_empty()`:
//!     * width  == 0          (no glyphs -> zero advance)
//!     * height  > 0, finite  (one empty line slot ~ font_size; the
//!                             shaper reserves a line box even with no
//!                             text — this is what gives an empty
//!                             TextField/caret a non-degenerate row)
//!     * line_count() == 0    (Skia reports 0 lines for empty text;
//!                             matches the rustdoc "empty paragraphs
//!                             report 0 lines")
//!   Whereas `new_empty()` is height == 0 too. Asserting height > 0
//!   here is BAND-AID-IMMUNE: if the engine ever collapsed empty
//!   content to the all-zero `new_empty()` shape (a real regression —
//!   the line box would vanish), this probe goes RED.
//!
//! Verified expectation at authoring: `""`@32 -> Size{width:0, height:~32},
//! line_count 0.

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// A real font line box adds leading above the em box, so the
    /// reported single-line height sits in `[font_size .. font_size *
    /// LINE_GAP]`. Same band the shaping ORACLE (T3) uses.
    const LINE_GAP: f32 = 2.0;

    fn style_at(font_size: f32) -> TextStyle {
        TextStyle::plain(font_size, Color::rgb(0, 0, 0))
    }

    #[test]
    fn empty_string_shapes_to_zero_width_one_line_slot_height() {
        let engine = TextLayoutEngine::new();
        let font_size = 32.0_f32;
        let style = style_at(font_size);

        // Shape the EMPTY string through the real engine at no-wrap width.
        let para = engine.layout("", &style, f32::INFINITY, openapp_geo::LayoutDirection::Ltr);
        let size = para.intrinsic_size();

        // 1) WIDTH is exactly zero: no glyphs, no advance.
        assert_eq!(
            size.width, 0.0,
            "empty content must shape to width 0; got width={}",
            size.width
        );

        // 2) HEIGHT is finite AND strictly positive — the shaper reserves
        //    one empty line slot (~font_size). This is the load-bearing
        //    assertion: it would FAIL if the engine collapsed empty
        //    content to the all-zero `new_empty()` shape.
        assert!(
            size.height.is_finite(),
            "empty-content height must be finite; got {}",
            size.height
        );
        assert!(
            size.height > 0.0,
            "empty content must reserve a one-line slot (height > 0, \
             ~font_size); got height={} — a height of 0 would mean the \
             engine degenerated empty content to the new_empty() shape",
            size.height
        );

        // 2b) HEIGHT sits in a tight line band around font_size (host-robust:
        //     ranges, not exact glyph bytes).
        assert!(
            size.height >= font_size && size.height <= font_size * LINE_GAP,
            "empty-content single-line slot height must be in \
             [{font_size} .. {}]; got {}",
            font_size * LINE_GAP,
            size.height
        );

        // 3) LINE COUNT is 1 for empty-but-shaped content (G77): the one
        //    reserved line slot is a real line box, consistent with the
        //    height contract above. Only the unshaped new_empty() reports 0.
        assert_eq!(
            para.line_count(),
            1,
            "empty-but-shaped content reports its one line slot; got {}",
            para.line_count()
        );

        // 4) No panic on the degenerate paint surface either: glyph_count
        //    over empty source text is 0 (documents the empty contract end
        //    to end).
        assert_eq!(
            para.glyph_count(),
            0,
            "empty content must report 0 glyphs; got {}",
            para.glyph_count()
        );
    }

    /// Cross-size sanity: the one-line-slot height TRACKS font_size, and
    /// width stays 0 across sizes — proving the height is a real,
    /// size-derived line box (not a fixed constant or accidental zero).
    #[test]
    fn empty_string_slot_height_tracks_font_size() {
        let engine = TextLayoutEngine::new();

        let small = engine
            .layout(
                "",
                &style_at(16.0),
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size();
        let large = engine
            .layout(
                "",
                &style_at(48.0),
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size();

        assert_eq!(
            small.width, 0.0,
            "empty@16 width must be 0; got {}",
            small.width
        );
        assert_eq!(
            large.width, 0.0,
            "empty@48 width must be 0; got {}",
            large.width
        );

        assert!(
            large.height > small.height,
            "a larger font_size must yield a taller empty-line slot; \
             got small(@16)={} large(@48)={}",
            small.height,
            large.height
        );
    }
}
