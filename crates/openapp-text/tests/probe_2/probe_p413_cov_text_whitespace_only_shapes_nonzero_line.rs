//! Phase 4.13 COVERAGE probe [text/shaping] — whitespace-only content.
//!
//! SEAM: `TextLayoutEngine::layout(s, &style, INFINITY)` -> Skia
//! textlayout shaping (openapp-text `layout.rs` -> `paragraph.rs`).
//! The reported `intrinsic_size().width` comes from the shaper's
//! `max_intrinsic_width()` (paragraph.rs:640), `height` from
//! `height()` (paragraph.rs:641), and `line_count()` from
//! paragraph.rs:521.
//!
//! POSITIVE-PATH CORRECTNESS CLAIM (GREEN-expected): a run of spaces
//! is *real content*. The shaper must NOT collapse/trim whitespace to
//! the empty paragraph. Five spaces shaped at INFINITY width must:
//!   1. report a STRICTLY POSITIVE width — the space glyph's advance
//!      is accumulated five times (no trimming of the run);
//!   2. occupy exactly ONE line (`line_count() == 1`);
//!   3. report a height of about one line of the requested font_size
//!      (the line box is sized by the font, not the absence of ink).
//!
//! This is the unprobed whitespace edge of the content matrix. The
//! existing engine tests shape only word-bearing strings; the in-source
//! zero-size test (`paragraph.rs:intrinsic_size_for_empty_paragraph_is_zero`)
//! exercises `new_empty()` — a paragraph that was never given any text —
//! NOT a shaped whitespace run. To pin the distinction at the same
//! observable, this probe also lays out the EMPTY STRING through the
//! same engine and asserts the whitespace run is genuinely WIDER than
//! it: whitespace carries advance, emptiness does not.
//!
//! Band-aid immunity: the width assertion is `> 0.0` on the shaped
//! whitespace AND `whitespace_width > empty_width`, so a regression
//! that trimmed leading/trailing/all whitespace (collapsing the run to
//! zero advance, i.e. to the empty shape) would FLIP this RED. The
//! line-count and height bands would fail if the shaper dropped the
//! line box for an all-whitespace paragraph.
//!
//! Status: GREEN expected (the shaper preserves whitespace runs). If it
//! FAILS, a NEW whitespace-collapse defect has been surfaced — record
//! it, do not fix.

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// A plain black style at the given size (same helper the oracle uses).
    fn style_at(font_size: f32) -> TextStyle {
        TextStyle::plain(font_size, Color::rgb(0, 0, 0))
    }

    /// Real fonts add leading above the em box, so one line is
    /// `font_size` times a modest line-height factor. `2.0` is a
    /// font-portable ceiling — wide enough that no sane default font
    /// exceeds it for a single line, tight enough that a *collapsed*
    /// height (0 / 1 / 4px) cannot sneak through. (Mirrors the oracle's
    /// `SINGLE_LINE_HEIGHT_CEILING`.)
    const SINGLE_LINE_HEIGHT_CEILING: f32 = 2.0;

    #[test]
    fn whitespace_only_shapes_one_nonzero_width_line() {
        let engine = TextLayoutEngine::new();
        let font_size = 32.0_f32;
        let style = style_at(font_size);

        // Five spaces — a pure-whitespace run at no-wrap width.
        let spaces = engine.layout(
            "     ",
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let s = spaces.intrinsic_size();

        // (1) The space advances accumulate to a STRICTLY POSITIVE width.
        // A whitespace-trimming regression would collapse this to 0.0.
        assert!(
            s.width > 0.0,
            "whitespace-only run must shape to a positive width (space \
             advances are preserved, not trimmed); got width={}",
            s.width
        );

        // (2) Exactly ONE line — whitespace does not introduce breaks at
        // INFINITY width, and the line box is not dropped.
        assert_eq!(
            spaces.line_count(),
            1,
            "whitespace-only run at INFINITY width must occupy exactly \
             one line; got {} lines",
            spaces.line_count()
        );

        // (3) Height is about one line of the requested font_size. The
        // floor (>= font_size) is the band-aid-immune guard a collapsed
        // line height (0/1/4px) would violate; the ceiling rejects a
        // runaway / accidental second line.
        assert!(
            s.height >= font_size,
            "whitespace-only one-line height must be >= font_size; \
             got height={} for font_size={font_size}",
            s.height
        );
        assert!(
            s.height <= font_size * SINGLE_LINE_HEIGHT_CEILING,
            "whitespace-only one-line height must be <= font_size * {SINGLE_LINE_HEIGHT_CEILING}; \
             got height={} for font_size={font_size}",
            s.height
        );
    }

    #[test]
    fn whitespace_only_is_strictly_wider_than_empty_string() {
        let engine = TextLayoutEngine::new();
        let style = style_at(32.0);

        // Same engine, same style, two contents: a whitespace run vs the
        // empty string. The contrast pins the load-bearing distinction —
        // whitespace carries advance, emptiness carries none.
        let empty_width = engine
            .layout("", &style, f32::INFINITY, openapp_geo::LayoutDirection::Ltr)
            .intrinsic_size()
            .width;
        let spaces_width = engine
            .layout(
                "     ",
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .width;

        // The whitespace run is genuinely WIDER than the empty shape.
        // If a regression trimmed the run to nothing, this collapses to
        // `spaces_width == empty_width` and flips RED.
        assert!(
            spaces_width > empty_width,
            "whitespace-only run must be strictly wider than the empty \
             string (spaces have advance, empty has none); \
             spaces_width={spaces_width} empty_width={empty_width}"
        );
    }
}
