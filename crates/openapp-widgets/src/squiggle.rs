//! The misspelled-word squiggle paint overlay.
//!
//! A wavy underline painted under each misspelled word range *in the text-widget
//! paint pass*, drawn as a short run of small `fill_rect` "bristles" along the
//! bottom edge of the word's layout rect(s). The squiggle is a
//! paint-OVERLAY, **NOT** a Skia text-decoration.
//!
//! # Why a paint-overlay, not a Skia text-decoration
//!
//! A Skia `TextDecoration` (`WAVY` underline on a run's `TextStyle`) is rejected
//! for two independent reasons:
//!
//! 1. **It collides with link underlines.** The `RichStyle` link / underline
//!    attribute is rendered through Skia's per-run decoration map
//!    (`openapp-text/src/layout.rs` `TextDecoration::Underline → UNDERLINE`); a
//!    misspelling overlapping a link can't add a *second*, differently-shaped
//!    decoration to the same glyphs.
//! 2. **It can't track WORD ranges independent of styling.** Misspelled spans are
//!    *word*-bounded and arrive asynchronously from the spell-check worker
//!    *after* shaping, cross-cutting the style runs arbitrarily. A text-decoration
//!    is baked at shaping time per style-run; re-shaping on every spell result to
//!    bake decorations would re-flow layout and be wrong + slow.
//!
//! The overlay sidesteps both: it draws *over* the (already-shaped, unchanged)
//! paragraph, reading word-range geometry from it, so it is orthogonal to styling
//! and re-draws cheaply each frame with no re-layout.
//!
//! # Why a `fill_rect` bristle run, not a `stroke_path` wavy line
//!
//! The natural primitive would be `Painter::stroke_path` over a zig-zag/quadratic
//! `Path`. The squiggle draws `fill_rect` bristles instead, because the test
//! substrate observes them directly: the `MockPainter` records each `fill_rect`
//! as `PaintCall::FillRect { rect, paint }` with a `.rect()` accessor, so every
//! bristle's confinement to its word is witnessable rect by rect.
//!
//! So the squiggle is a run of small filled rectangles (a 1–2px-tall bristle
//! every few pixels, alternating y-offset to read as "wavy") spanning each word's
//! layout rect(s). The visible result is a wavy underline; the *test-observable*
//! result is a set of `FillRect` rects confined to the word's layout band. The
//! bristle run could be swapped for a single `stroke_path` with zero change to
//! this overlay's geometry contract.
//! v1 (the `-a` scope), not a band-aid.
//!
//! # Coordinate convention
//!
//! `selection_rects(range)` returns the word's rect(s) in *paragraph-local*
//! coordinates (the same query that drives selection-highlight geometry). The
//! overlay offsets each bristle by the paragraph's paint anchor — `bounds.origin`
//! for the base `TextArea`, or `bounds.origin + PADDING` for `TextField` /
//! `RichTextField` / `RichTextArea` — exactly the anchor each widget passes to
//! `draw_paragraph` (and to the caret rect). So the squiggle lands in pixel-exact
//! register with the glyphs.
//!
//! # No public surface
//!
//! Everything here is `pub(crate)`; the helper is called from the four text-widget
//! `paint` bodies. No public type, trait, or free function is exposed.

use std::ops::Range;

type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_text::LaidOutParagraph;
use openapp_widget::PaintCtx;

/// Height (logical px) of each squiggle bristle — thin so the union reads as an
/// underline, and so the witness can tell a squiggle bristle apart from the much
/// taller caret rect (`DEFAULT_FONT_SIZE * 1.4 ≈ 19.6px`) by height alone.
const BRISTLE_HEIGHT: f32 = 2.0;

/// Width (logical px) of each bristle.
const BRISTLE_WIDTH: f32 = 2.0;

/// Horizontal stride between successive bristle starts. A stride slightly larger
/// than the width leaves a small gap, so the run reads as a dashed/wavy line
/// rather than a solid bar.
const BRISTLE_STRIDE: f32 = 3.0;

/// The peak-to-trough vertical wiggle: even bristles sit at the band bottom, odd
/// bristles ride `WAVE_AMPLITUDE` higher, giving the underline its wavy read.
/// Kept small so every bristle stays within the word rect's lower portion.
const WAVE_AMPLITUDE: f32 = 1.5;

/// Paint a wavy-underline overlay under each misspelled word range.
///
/// For each byte range in `misspelled`, the word's per-visual-line layout rect(s)
/// are fetched from the already-shaped `para` via
/// [`LaidOutParagraph::selection_rects`] (paragraph-local coords); a run of small
/// [`Painter::fill_rect`](openapp_paint::Painter::fill_rect) bristles is emitted
/// along the bottom edge of each word rect, offset by `bounds_origin`, in `color`
/// (the widget/theme error color — a misspelling marker is presentation state,
/// NOT a `RichStyle` attribute).
///
/// Every bristle is clamped to its word rect's horizontal extent, so a bristle
/// never falls outside the misspelled word's band (the confinement rule —
/// the overlay tracks word ranges independent of styling and never bleeds over a
/// correctly-spelled neighbor). An empty `misspelled` slice emits nothing.
pub(crate) fn paint_misspelled_squiggles(
    ctx: &mut PaintCtx<'_>,
    para: &LaidOutParagraph,
    bounds_origin: Point,
    misspelled: &[Range<usize>],
    color: Color,
) {
    if misspelled.is_empty() {
        return;
    }
    let paint = Paint::Solid(color);
    for range in misspelled {
        // Fast-path skip for a degenerate (empty / reversed) range. This is
        // SUBSUMED by `LaidOutParagraph::selection_rects`, which itself returns an
        // empty Vec for `start >= end` (paragraph.rs:445) → zero bristles either
        // way; a mutant flipping `>=`↔`>` here is EQUIVALENT (the zero-width case
        // produces no bristle through the downstream guard regardless).
        if range.start >= range.end {
            continue;
        }
        // One rect per visual line the word intersects (a v1 word never wraps,
        // but `selection_rects` handles a multi-line span robustly, so the
        // bristle loop honors each rect with no special-casing).
        for word_rect in para.selection_rects(range.clone()) {
            paint_bristles_for_word_rect(ctx, word_rect, bounds_origin, &paint);
        }
    }
}

/// Emit the bristle run for ONE word rect (paragraph-local), offset by
/// `bounds_origin`. Each bristle's horizontal extent is clamped to the word
/// rect's `[min_x, max_x]` so nothing paints outside the word's band.
fn paint_bristles_for_word_rect(
    ctx: &mut PaintCtx<'_>,
    word_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    bounds_origin: Point,
    paint: &Paint,
) {
    let word_min_x = bounds_origin.x + word_rect.origin.x;
    let word_max_x = bounds_origin.x + word_rect.origin.x + word_rect.size.width;
    // Degenerate (zero-/negative-width) word rect: nothing to underline. This is
    // SUBSUMED by the `while x < word_max_x` loop below (with `x == word_min_x ==
    // word_max_x` the loop body never runs → zero bristles), so a mutant flipping
    // `<=`↔`<` here is EQUIVALENT; kept as an explicit early-out.
    if word_max_x <= word_min_x {
        return;
    }
    // Bottom band of the word rect. `band_bottom` is the lowest bristle pixel;
    // odd bristles ride `WAVE_AMPLITUDE` above it. Both stay inside the word
    // rect's lower portion (BRISTLE_HEIGHT + WAVE_AMPLITUDE is small).
    let band_bottom = bounds_origin.y + word_rect.origin.y + word_rect.size.height;

    let mut x = word_min_x;
    let mut i: u32 = 0;
    while x < word_max_x {
        // Clamp the bristle's right edge to the word's right edge — confinement.
        let right = (x + BRISTLE_WIDTH).min(word_max_x);
        let width = right - x;
        // Dead-defensive: the loop guard `x < word_max_x` makes both `x + BRISTLE_WIDTH`
        // and `word_max_x` strictly greater than `x`, so `right > x` and `width > 0`
        // always inside the loop. This break is unreachable given the invariant — a
        // mutant flipping `<=`↔`<` here is EQUIVALENT (kept as a belt-and-braces NaN
        // / future-stride-change guard).
        if width <= 0.0 {
            break;
        }
        // Alternate the vertical offset so the run reads as wavy. The two-distinct-
        // offsets-with-WAVE_AMPLITUDE-gap shape is pinned by
        // `bristles_actually_wiggle_two_distinct_y_offsets` (a "flatten" mutant
        // dies there). NOTE: the PARITY (`i % 2 == 0` vs `== 1`) is a cosmetic
        // phase shift — flipping it yields an identically-wavy underline (same two
        // offsets, same amplitude), so that specific mutant is EQUIVALENT.
        let y_top = if i % 2 == 0 {
            band_bottom - BRISTLE_HEIGHT
        } else {
            band_bottom - BRISTLE_HEIGHT - WAVE_AMPLITUDE
        };
        ctx.painter
            .fill_rect(Rect::new(x, y_top, width, BRISTLE_HEIGHT), paint);
        x += BRISTLE_STRIDE;
        i += 1;
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Inline unit tests — Phase 6 hardening. `paint_misspelled_squiggles` is
// `pub(crate)`, so it is exercised here directly with ARBITRARY in-bounds
// spans (the integration witness `tests/p6_10_squiggle_overlay_geometry.rs`
// drives the full `TextField::paint` round-trip for a single span; these
// cover the multi-span / disjoint / wrap / multi-byte / degenerate arms the
// round-trip can't easily seed). Every observable is the REAL recorded
// `FillRect` rect geometry, checked against the SAME paragraph's
// `selection_rects` ground truth — no return value / count proxy.
//
// Requires `openapp-paint/__test-support` for `MockPainter`; the lib-test build
// activates it via the crate `__test-support` feature. Run:
// `cargo test -p openapp-widgets --features __test-support,spellcheck --lib squiggle`.
// ─────────────────────────────────────────────────────────────────────────
#[cfg(all(test, feature = "__test-support"))]
mod tests {
    use super::*;
    use std::num::NonZeroU64;

    use openapp_paint::test_support::mock::{MockPainter, PaintCall};
    use openapp_paint::Painter;
    use openapp_style::ComputedStyle;
    use openapp_text::{LaidOutParagraph, RichStyle, StyledString, TextLayoutEngine, TextStyle};
    use openapp_widget::{PaintCtx, WidgetArena, WidgetId};

    const FONT: f32 = 14.0;
    /// A bristle color distinct from anything else the test paints (we paint
    /// ONLY squiggles into the mock, so every recorded FillRect is a bristle —
    /// but use a recognizable color for clarity).
    fn squiggle_color() -> Color {
        Color::rgb(0xFF, 0x3B, 0x30)
    }

    fn para(text: &str) -> LaidOutParagraph {
        LaidOutParagraph::from_simple_string(
            text,
            FONT,
            Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        )
    }

    /// A genuinely soft-wrapped paragraph at `width`, laid out through the same
    /// `layout_styled` path the `RichTextArea` paint body uses.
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

    /// Run the overlay against `spans` (paragraph-local; `bounds_origin` is the
    /// paint anchor) and return the recorded bristle rects.
    fn run(
        text: &str,
        spans: &[Range<usize>],
        bounds_origin: Point,
        line_width: f32,
    ) -> (Vec<Rect>, LaidOutParagraph) {
        let p = if line_width.is_finite() {
            wrapped_para(text, line_width)
        } else {
            para(text)
        };
        let theme = ComputedStyle::root_default();
        let mut painter = MockPainter::new();
        let arena = WidgetArena::new();
        let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
        {
            // Phase 5.8 `p58-02` — `PaintCtx.theme` is owned; clone the local in.
            let mut ctx = PaintCtx::new(
                &mut painter as &mut dyn Painter,
                theme.clone(),
                1.0,
                id,
                &arena,
            );
            paint_misspelled_squiggles(&mut ctx, &p, bounds_origin, spans, squiggle_color());
        }
        let rects = painter
            .calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::FillRect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        (rects, p)
    }

    /// Single-span convenience over [`run`] (avoids a one-element array literal).
    fn run1(
        text: &str,
        span: Range<usize>,
        bounds_origin: Point,
        line_width: f32,
    ) -> (Vec<Rect>, LaidOutParagraph) {
        run(text, std::slice::from_ref(&span), bounds_origin, line_width)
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
    fn empty_span_set_paints_nothing() {
        let anchor = Point::new(5.0, 3.0);
        let (rects, _p) = run("hello world", &[], anchor, f32::INFINITY);
        assert!(rects.is_empty(), "empty span set must paint zero bristles");
    }

    #[test]
    fn zero_width_range_paints_nothing() {
        // A start>=end range is skipped (no selection_rects call, no bristle).
        let anchor = Point::new(5.0, 3.0);
        #[allow(clippy::reversed_empty_ranges)]
        let span = 3..3;
        let (rects, _p) = run1("hello", span, anchor, f32::INFINITY);
        assert!(
            rects.is_empty(),
            "a degenerate (empty) range paints nothing"
        );
    }

    #[test]
    fn single_span_bristles_confined_to_word_band() {
        // "hello wrold ok": flag "wrold" 6..11; assert bristles within its band
        // and NOT over "hello" / "ok".
        let anchor = Point::new(20.0, 12.0);
        let (rects, p) = run1("hello wrold ok", 6..11, anchor, f32::INFINITY);
        assert!(!rects.is_empty(), "the word must be underlined");
        let b = band(&p, 6..11, anchor);
        let (bmin, bmax) = (min_x(&b), max_x(&b));
        for r in &rects {
            let l = r.origin.x;
            let rr = r.origin.x + r.size.width;
            assert!(
                l >= bmin - 1.0 && rr <= bmax + 1.0,
                "bristle {l}..{rr} must stay within the word band {bmin}..{bmax}"
            );
        }
        // Coverage: the bristle union spans the word's full width.
        assert!(
            max_x(&rects) - min_x(&rects) >= (bmax - bmin) - 3.0,
            "must span the whole word"
        );
    }

    #[test]
    fn disjoint_spans_produce_disjoint_bristle_groups() {
        // Two non-contiguous misspelled words: "wrold" (6..11) and a later
        // "teh" — "hello wrold and teh end". Each group must stay within its
        // own band, and the two groups must NOT overlap.
        let text = "hello wrold and teh end";
        let w1 = 6..11; // wrold
        let w2 = 16..19; // teh
        let anchor = Point::new(4.0, 2.0);
        let (rects, p) = run(text, &[w1.clone(), w2.clone()], anchor, f32::INFINITY);
        assert!(!rects.is_empty());
        let b1 = band(&p, w1, anchor);
        let b2 = band(&p, w2, anchor);
        let (b1min, b1max) = (min_x(&b1), max_x(&b1));
        let (b2min, b2max) = (min_x(&b2), max_x(&b2));
        // Every bristle belongs to exactly one band.
        for r in &rects {
            let mid = r.origin.x + r.size.width * 0.5;
            let in1 = mid >= b1min - 1.0 && mid <= b1max + 1.0;
            let in2 = mid >= b2min - 1.0 && mid <= b2max + 1.0;
            assert!(
                in1 ^ in2,
                "bristle at x={mid} must lie in exactly ONE word band \
                 ([{b1min}..{b1max}] xor [{b2min}..{b2max}]) — disjoint groups"
            );
        }
        // Both groups must be non-empty (each word underlined).
        let g1 = rects.iter().filter(|r| {
            let m = r.origin.x + r.size.width * 0.5;
            m >= b1min - 1.0 && m <= b1max + 1.0
        });
        let g2 = rects.iter().filter(|r| {
            let m = r.origin.x + r.size.width * 0.5;
            m >= b2min - 1.0 && m <= b2max + 1.0
        });
        assert!(
            g1.count() > 0 && g2.count() > 0,
            "both words must be underlined"
        );
        // The gap between the two words carries NO bristle.
        let gap_lo = b1max + 1.0;
        let gap_hi = b2min - 1.0;
        if gap_hi > gap_lo {
            for r in &rects {
                let m = r.origin.x + r.size.width * 0.5;
                assert!(
                    m <= gap_lo || m >= gap_hi,
                    "no bristle may fall in the inter-word gap {gap_lo}..{gap_hi}; got x={m}"
                );
            }
        }
    }

    #[test]
    fn soft_wrapped_word_underlines_each_line_fragment() {
        // A misspelled span covering MULTIPLE words that soft-wrap across two
        // visual lines (`layout_styled` breaks on word boundaries, not mid-token,
        // so a single long token never wraps — a multi-word span is the only way
        // `selection_rects` returns >= 2 rects). The overlay must emit bristles
        // confined to EACH per-line fragment, with NO bristle past any fragment's
        // x-extent. Drives the multi-rect arm of `paint_misspelled_squiggles`'s
        // `for word_rect in selection_rects(..)` loop.
        let text = "alpha beta gamma delta epsilon";
        let anchor = Point::new(3.0, 3.0);
        // Width 120 wraps this into exactly 2 visual-line fragments (probed).
        let (rects, p) = run1(text, 0..text.len(), anchor, 120.0);
        let b = band(&p, 0..text.len(), anchor);
        // Self-check: the witness only asserts the multi-rect case when wrap
        // actually produced >= 2 fragments (deterministic for this width, but
        // guard so the test stays honest if shaping changes).
        assert!(
            b.len() >= 2,
            "the multi-word span must wrap into >= 2 line fragments at width 120 \
             to exercise the multi-rect overlay arm; got {} fragment(s)",
            b.len()
        );
        if b.len() >= 2 {
            assert!(!rects.is_empty(), "wrapped span must still be underlined");
            // Every bristle must lie within the union of the per-line bands.
            for r in &rects {
                let mid_x = r.origin.x + r.size.width * 0.5;
                let inside_some = b.iter().any(|frag| {
                    mid_x >= frag.origin.x - 1.0 && mid_x <= frag.origin.x + frag.size.width + 1.0
                });
                assert!(
                    inside_some,
                    "bristle at x={mid_x} must lie within SOME line fragment's band"
                );
            }
            // The two fragments live on DISTINCT visual lines (distinct y-tops),
            // confirming a real vertical wrap, and bristles appear on each line.
            let frag_tops: std::collections::BTreeSet<i64> = b
                .iter()
                .map(|f| (f.origin.y * 10.0).round() as i64)
                .collect();
            assert!(
                frag_tops.len() >= 2,
                "the wrapped fragments must sit on >= 2 distinct visual lines: {frag_tops:?}"
            );
        } else {
            // Unreachable given the assert above; kept so the branch is total.
            assert!(!rects.is_empty());
        }
    }

    #[test]
    fn multibyte_word_maps_to_the_correct_cluster_band() {
        // "x café y": flag "café" (bytes 2..7; 'é' is 2 bytes). The bristles
        // must cover the café cluster band and not the surrounding ASCII.
        let text = "x café y";
        let start = text.find("café").unwrap();
        let end = start + "café".len();
        let anchor = Point::new(10.0, 6.0);
        let (rects, p) = run1(text, start..end, anchor, f32::INFINITY);
        assert!(!rects.is_empty(), "the multi-byte word must be underlined");
        let b = band(&p, start..end, anchor);
        let (bmin, bmax) = (min_x(&b), max_x(&b));
        for r in &rects {
            let l = r.origin.x;
            let rr = r.origin.x + r.size.width;
            assert!(
                l >= bmin - 1.0 && rr <= bmax + 1.0,
                "bristle {l}..{rr} must stay within the café cluster band {bmin}..{bmax}"
            );
        }
    }

    #[test]
    fn bristles_sit_in_the_lower_underline_band() {
        // Each bristle must ride the word rect's bottom edge (an underline), not
        // over the glyph top half. Assert every bristle's top is >= band mid.
        let anchor = Point::new(8.0, 8.0);
        let (rects, p) = run1("hello wrold ok", 6..11, anchor, f32::INFINITY);
        let b = band(&p, 6..11, anchor);
        let top = b.iter().map(|r| r.origin.y).fold(f32::INFINITY, f32::min);
        let bottom = b
            .iter()
            .map(|r| r.origin.y + r.size.height)
            .fold(f32::NEG_INFINITY, f32::max);
        let mid = (top + bottom) * 0.5;
        for r in &rects {
            assert!(
                r.origin.y >= mid - 1.0,
                "bristle top {} must sit in the lower underline band (>= mid {mid})",
                r.origin.y
            );
        }
    }

    #[test]
    fn bristles_actually_wiggle_two_distinct_y_offsets() {
        // The whole point of D8 is a WAVY underline (distinguishable from a flat
        // link underline). Pin that the bristle run is NOT a flat straight line:
        // a sufficiently wide word produces >= 2 bristles whose tops sit at TWO
        // distinct y-offsets, and the gap between them is exactly WAVE_AMPLITUDE.
        // A "flatten the wave" mutant (both branches emit the same y_top) →
        // single distinct offset → this dies.
        let anchor = Point::new(8.0, 8.0);
        // "wrold" is wide enough to span several bristle strides → >= 2 bristles.
        let (rects, _p) = run1("hello wrold ok", 6..11, anchor, f32::INFINITY);
        assert!(
            rects.len() >= 2,
            "the word must be wide enough to emit >= 2 bristles to observe a wiggle"
        );
        // Distinct bristle TOPS (round to 0.01px to fold f32 noise).
        let mut tops: Vec<i64> = rects
            .iter()
            .map(|r| (r.origin.y * 100.0).round() as i64)
            .collect();
        tops.sort_unstable();
        tops.dedup();
        assert_eq!(
            tops.len(),
            2,
            "a wavy underline must alternate between EXACTLY two y-offsets \
             (band-bottom and band-bottom - WAVE_AMPLITUDE); a flat run has 1: {tops:?}"
        );
        // The two offsets differ by exactly WAVE_AMPLITUDE (1.5px → 150 hundredths).
        let delta = tops[1] - tops[0];
        assert_eq!(
            delta,
            (WAVE_AMPLITUDE * 100.0).round() as i64,
            "the wiggle amplitude must equal WAVE_AMPLITUDE ({WAVE_AMPLITUDE}px)"
        );
    }

    // ── proptest — confinement invariant over arbitrary in-bounds spans on a
    //    fixed ASCII paragraph: EVERY bristle's horizontal extent stays within
    //    the union of the requested spans' selection_rects bands; painting
    //    never panics. ──
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        #[test]
        fn every_bristle_confined_to_some_requested_span_band(
            // Up to 3 in-bounds spans on a fixed 22-char ASCII line.
            raw in proptest::collection::vec((0usize..22, 0usize..22), 0..3),
        ) {
            let text = "alpha bravo charlie do"; // 22 bytes, ASCII
            let spans: Vec<Range<usize>> = raw
                .into_iter()
                .map(|(a, b)| a.min(b)..a.max(b))
                .filter(|r| r.start < r.end && r.end <= text.len())
                .collect();
            let anchor = Point::new (  7.0,  5.0 );
            let (rects, p) = run(text, &spans, anchor, f32::INFINITY);
            // Union of all requested bands.
            let mut bands: Vec<Rect> = Vec::new();
            for s in &spans {
                bands.extend(band(&p, s.clone(), anchor));
            }
            for r in &rects {
                let mid = r.origin.x + r.size.width * 0.5;
                let inside = bands.iter().any(|bd| {
                    mid >= bd.origin.x - 1.0 && mid <= bd.origin.x + bd.size.width + 1.0
                });
                prop_assert!(
                    inside,
                    "bristle at x={} escaped every requested span band", mid
                );
            }
            // No spans → no bristles.
            if spans.is_empty() {
                prop_assert!(rects.is_empty());
            }
        }
    }
}
