//! **Shared IME composition (pre-edit) underline overlay.**
//!
//! While an IME composition is in flight the provisional "marked" text lives in
//! the model with a [`TextModel::composition_range`] marker. Native platforms
//! draw a thin underline UNDER exactly that marked run — the "composition in
//! progress" affordance — so the user can tell the provisional preedit apart
//! from already-committed text. Without it the preedit renders pixel-identical
//! to committed text.
//!
//! [`code_area`](crate::code_area) draws its own inline underline (it splices
//! the preedit into a paint-time composed string, model-untouched). The four
//! REGISTERED-model widgets ([`TextField`](crate::TextField) /
//! [`TextArea`](crate::TextArea) / [`RichTextField`](crate::RichTextField) /
//! [`RichTextArea`](crate::RichTextArea)) carry the composition IN the model, so
//! their already-shaped paragraph already contains the preedit glyphs — they
//! only need the underline drawn over the composition run's layout rect(s). This
//! module is the ONE mechanism they share (no per-widget bolt-on), sibling of
//! [`crate::squiggle`]'s misspelled-word overlay:
//!
//!   * [`preedit_display_range`] resolves the model-byte composition range into
//!     the DISPLAY byte range the widget's shaped paragraph indexes (identity
//!     under no transform; folded under a `text_transform`; suppressed under
//!     `password`, where marked text is not shown), and
//!   * [`paint_preedit_underline`] draws a thin `fill_rect` underline along the
//!     bottom edge of each of the composition run's `selection_rects`, offset by
//!     the widget's paint anchor.
//!
//! # Why `selection_rects`, not `caret_rect(start)..caret_rect(end)`
//!
//! A composition can soft-wrap across visual lines in the (multi-line) area
//! widgets; [`LaidOutParagraph::selection_rects`] returns one rect per visual
//! line the run intersects, so the underline follows the wrap. A pair of
//! `caret_rect` x-values would draw one flat bar straddling the wrap. Using
//! `selection_rects` also puts the underline in pixel-exact register with the
//! selection-highlight + squiggle overlays (the same geometry query).
//!
//! # Coordinate convention
//!
//! `selection_rects(range)` returns paragraph-LOCAL rects; the caller passes the
//! paint anchor (`bounds.origin + PADDING` for the field/rich widgets,
//! `content_origin` for `TextArea`/`RichTextArea` — the SAME anchor each widget
//! hands `draw_paragraph`), so the underline lands under the glyphs it marks.
//!
//! # No public surface
//!
//! Everything here is `pub(crate)`; called from the four widget `paint` bodies.

use std::ops::Range;

type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_text::{DisplayFold, DisplayMap, LaidOutParagraph, TextModel};
use openapp_widget::PaintCtx;

/// Thickness (logical px) of the composition underline — thin, so it reads as a
/// composition affordance and (in a test) is distinguishable from the much
/// taller caret bar (`font * line_height ≈ 19.6px`) by height alone.
pub(crate) const PREEDIT_UNDERLINE_HEIGHT: f32 = 1.5;

/// Resolve the model-byte composition range (if any) into the DISPLAY byte range
/// the widget's shaped `para` indexes, through the field's [`DisplayMap`] (the
/// same map the caret / selection / hit-test cross):
///
///   * No active composition ⇒ `None`.
///   * A masked field ⇒ `None` — native secure fields do not show marked text
///     (policy: the map would map it, the widget declines to underline it).
///   * Otherwise both endpoints map through `map` (identity for a plain field).
///
/// The map is built over the model's PLAINTEXT, which is exactly the text
/// content every widget's paint paragraph is shaped over — a `RichStyle` run
/// carries no extra bytes, so the mapping is uniform across the plain + rich
/// variants. The returned range therefore indexes each widget's `para` directly.
pub(crate) fn preedit_display_range<M: TextModel + ?Sized>(
    model: &M,
    map: &DisplayMap,
) -> Option<Range<usize>> {
    let comp = model.composition_range()?;
    if comp.start >= comp.end || map.fold() == DisplayFold::Mask {
        return None;
    }
    let start = map.to_display(comp.start);
    let end = map.to_display(comp.end);
    (start < end).then_some(start..end)
}

/// Draw the composition underline: a thin [`Painter::fill_rect`] along the bottom
/// edge of each of `range`'s `selection_rects` in `para`, offset by `anchor`, in
/// `color`. `range` is a DISPLAY byte range (from [`preedit_display_range`]).
///
/// A degenerate (empty / reversed) or out-of-paragraph range paints nothing. The
/// range is clamped to the paragraph's text length before it reaches
/// `selection_rects` (which `debug_assert!`s `range.end <= text_len`), so a stale
/// composition marker against a just-reshaped paragraph cannot panic.
pub(crate) fn paint_preedit_underline(
    ctx: &mut PaintCtx<'_>,
    para: &LaidOutParagraph,
    anchor: Point,
    range: Range<usize>,
    color: Color,
) {
    let text_len = para.text_byte_len();
    let start = range.start.min(text_len);
    let end = range.end.min(text_len);
    if start >= end {
        return;
    }
    let paint = Paint::Solid(color);
    for r in para.selection_rects(start..end) {
        if r.size.width <= 0.0 {
            continue;
        }
        // The underline rides the bottom edge of the run's (tight) layout rect —
        // its bottom flush with the rect bottom, `PREEDIT_UNDERLINE_HEIGHT` tall,
        // so it reads as an underline just below the marked glyphs.
        let top = anchor.y + r.origin.y + r.size.height - PREEDIT_UNDERLINE_HEIGHT;
        ctx.painter.fill_rect(
            Rect::new(
                anchor.x + r.origin.x,
                top,
                r.size.width,
                PREEDIT_UNDERLINE_HEIGHT,
            ),
            &paint,
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Inline unit tests — the drawing helper is `pub(crate)`, exercised here with
// arbitrary in-bounds composition ranges (the integration witness
// `tests/pixel_ime_preedit_underline.rs` drives the full paint round-trip;
// these cover the geometry contract + adversarial spans the round-trip can't
// easily seed). Every observable is the REAL recorded `FillRect` geometry,
// checked against the SAME paragraph's `selection_rects` ground truth — no
// return value / count proxy.
//
// Run: `cargo test -p openapp-widgets --features __test-support --lib preedit_underline`.
// ─────────────────────────────────────────────────────────────────────────
#[cfg(all(test, feature = "__test-support"))]
mod tests {
    use super::*;
    use std::num::NonZeroU64;

    use openapp_paint::test_support::mock::{MockPainter, PaintCall};
    use openapp_paint::Painter;
    use openapp_style::ComputedStyle;
    use openapp_text::{RichStyle, StyledString, TextLayoutEngine, TextStyle};
    use openapp_widget::{PaintCtx, WidgetArena, WidgetId};

    const FONT: f32 = 14.0;

    fn ul_color() -> Color {
        Color::rgb(0x22, 0x22, 0x22)
    }

    fn para(text: &str) -> LaidOutParagraph {
        LaidOutParagraph::from_simple_string(
            text,
            FONT,
            Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        )
    }

    /// A genuinely soft-wrapped paragraph at `width` (same `layout_styled` path
    /// the area widgets use), for the multi-line composition arm.
    fn wrapped_para(text: &str, width: f32) -> LaidOutParagraph {
        let model = StyledString::with_text(text, RichStyle::default());
        let base = TextStyle::plain(FONT, Color::rgb(0, 0, 0));
        TextLayoutEngine::new().layout_styled(
            &model,
            &base,
            width,
            openapp_geo::LayoutDirection::Ltr,
        )
    }

    /// Run the overlay against `range` (paragraph-local; `anchor` is the paint
    /// anchor) and return the recorded underline rects.
    fn run(p: &LaidOutParagraph, range: Range<usize>, anchor: Point) -> Vec<Rect> {
        let theme = ComputedStyle::root_default();
        let mut painter = MockPainter::new();
        let arena = WidgetArena::new();
        // Fixture id: cfg(test) MockPainter fixture — the id is never resolved against the (empty) arena; PaintCtx only carries it for damage attribution. Same shape as the badge_count_overflow.rs / behav_badged_* fixtures (tests/-side, outside this scan).
        let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
        {
            let mut ctx = PaintCtx::new(
                &mut painter as &mut dyn Painter,
                theme.clone(),
                1.0,
                id,
                &arena,
            );
            paint_preedit_underline(&mut ctx, p, anchor, range, ul_color());
        }
        painter
            .calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::FillRect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect()
    }

    /// Ground-truth band for `range` in widget coords (selection_rects + anchor).
    fn band(p: &LaidOutParagraph, range: Range<usize>, anchor: Point) -> Vec<Rect> {
        p.selection_rects(range)
            .into_iter()
            .map(|r| {
                Rect::new(
                    r.origin.x + anchor.x,
                    r.origin.y + anchor.y,
                    r.size.width,
                    r.size.height,
                )
            })
            .collect()
    }

    fn min_x(rs: &[Rect]) -> f32 {
        rs.iter().map(|r| r.origin.x).fold(f32::INFINITY, f32::min)
    }
    fn max_x(rs: &[Rect]) -> f32 {
        rs.iter()
            .map(|r| r.origin.x + r.size.width)
            .fold(f32::NEG_INFINITY, f32::max)
    }

    #[test]
    fn underline_spans_exactly_the_composition_run() {
        // "ab[cde]fg": underline bytes 2..5, correct text on each side. The
        // underline union must span the run's band and NOT bleed onto `ab`/`fg`.
        let anchor = Point::new(20.0, 12.0);
        let p = para("abcdefg");
        let rects = run(&p, 2..5, anchor);
        assert!(!rects.is_empty(), "the composition run must be underlined");
        let b = band(&p, 2..5, anchor);
        let (bmin, bmax) = (min_x(&b), max_x(&b));
        let eps = 0.5_f32;
        for r in &rects {
            let (l, rr) = (r.origin.x, r.origin.x + r.size.width);
            assert!(
                l >= bmin - eps && rr <= bmax + eps,
                "underline {l}..{rr} must stay within the composition band {bmin}..{bmax} \
                 (no bleed onto neighboring committed text)"
            );
        }
        assert!(
            (max_x(&rects) - min_x(&rects)) >= (bmax - bmin) - eps,
            "the underline must span the WHOLE composition run"
        );
    }

    #[test]
    fn underline_rides_the_bottom_edge_thin() {
        // The underline is a THIN rect at the bottom of the run's layout rect —
        // an underline, not a full-height highlight or the tall caret bar.
        let anchor = Point::new(8.0, 8.0);
        let p = para("abcdefg");
        let rects = run(&p, 0..7, anchor);
        assert!(!rects.is_empty());
        let b = band(&p, 0..7, anchor);
        let band_bottom = b
            .iter()
            .map(|r| r.origin.y + r.size.height)
            .fold(f32::NEG_INFINITY, f32::max);
        let band_top = b.iter().map(|r| r.origin.y).fold(f32::INFINITY, f32::min);
        let band_mid = (band_top + band_bottom) * 0.5;
        for r in &rects {
            assert!(
                (r.size.height - PREEDIT_UNDERLINE_HEIGHT).abs() < 0.01,
                "underline height {} must equal PREEDIT_UNDERLINE_HEIGHT ({PREEDIT_UNDERLINE_HEIGHT})",
                r.size.height
            );
            assert!(
                r.origin.y >= band_mid,
                "underline top {} must sit in the run's LOWER band (>= mid {band_mid})",
                r.origin.y
            );
            let bottom = r.origin.y + r.size.height;
            assert!(
                (bottom - band_bottom).abs() < 0.6,
                "underline bottom {bottom} must be flush with the run bottom {band_bottom}"
            );
        }
    }

    #[test]
    fn empty_and_reversed_ranges_paint_nothing() {
        let anchor = Point::new(5.0, 3.0);
        let p = para("hello");
        #[allow(clippy::reversed_empty_ranges)]
        {
            assert!(
                run(&p, 3..3, anchor).is_empty(),
                "empty range paints nothing"
            );
            assert!(
                run(&p, 4..2, anchor).is_empty(),
                "reversed range paints nothing"
            );
        }
    }

    #[test]
    fn out_of_paragraph_range_is_clamped_no_panic() {
        // A stale composition marker past the reshaped paragraph must not panic
        // (the `selection_rects` debug_assert) — the helper clamps to text_len.
        let anchor = Point::new(5.0, 3.0);
        let p = para("hi"); // 2 bytes
        let rects = run(&p, 0..999, anchor);
        // Clamped to 0..2 → underlines the whole (short) run, no panic.
        let b = band(&p, 0..2, anchor);
        assert!(!rects.is_empty());
        assert!(max_x(&rects) <= max_x(&b) + 0.5);
    }

    #[test]
    fn multibyte_cjk_composition_maps_to_the_cluster_band() {
        // "x[こんにちは]" — underline the 5 CJK ideographs (bytes 1..16; each 3
        // bytes). The underline covers the CJK cluster band, not the ASCII `x`.
        let text = "xこんにちは";
        let start = text.find('こ').unwrap();
        let end = text.len();
        let anchor = Point::new(10.0, 6.0);
        let p = para(text);
        let rects = run(&p, start..end, anchor);
        assert!(!rects.is_empty(), "the CJK composition must be underlined");
        let b = band(&p, start..end, anchor);
        let (bmin, bmax) = (min_x(&b), max_x(&b));
        let eps = 0.5_f32;
        for r in &rects {
            let (l, rr) = (r.origin.x, r.origin.x + r.size.width);
            assert!(
                l >= bmin - eps && rr <= bmax + eps,
                "underline {l}..{rr} must stay within the CJK band {bmin}..{bmax}"
            );
        }
    }

    #[test]
    fn soft_wrapped_composition_underlines_each_line_fragment() {
        // A composition spanning multiple words that soft-wrap across two visual
        // lines: the underline must emit a rect per line fragment (follows the
        // wrap), each within its fragment's x-extent.
        let text = "alpha beta gamma delta epsilon";
        let anchor = Point::new(3.0, 3.0);
        let p = wrapped_para(text, 120.0);
        let b = band(&p, 0..text.len(), anchor);
        assert!(
            b.len() >= 2,
            "the composition must wrap into >= 2 fragments at width 120 to exercise \
             the multi-line arm; got {}",
            b.len()
        );
        let rects = run(&p, 0..text.len(), anchor);
        assert!(
            rects.len() >= 2,
            "a wrapped composition must underline each fragment"
        );
        // Distinct y-tops → the fragments sit on distinct visual lines.
        let tops: std::collections::BTreeSet<i64> = rects
            .iter()
            .map(|r| (r.origin.y * 10.0).round() as i64)
            .collect();
        assert!(
            tops.len() >= 2,
            "underline fragments must sit on >= 2 visual lines: {tops:?}"
        );
        // Every underline rect lies within SOME fragment band.
        for r in &rects {
            let mid = r.origin.x + r.size.width * 0.5;
            let inside = b
                .iter()
                .any(|f| mid >= f.origin.x - 1.0 && mid <= f.origin.x + f.size.width + 1.0);
            assert!(
                inside,
                "underline at x={mid} must lie within some line fragment"
            );
        }
    }
}
