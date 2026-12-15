//! Phase 4.13 COVERAGE PROBE — ScrollArea scrollbar THUMB height is
//! proportional to the viewport/content ratio (more content → shorter
//! thumb), clamped to the min-height floor.
//!
//! POSITIVE-PATH / CORRECTNESS focus. This pins the thumb-height ratio
//! math in `ScrollArea::scrollbar_geometry`
//! (`crates/openapp-widgets/src/scroll.rs` ~:604-613):
//!
//! ```ignore
//! let raw_thumb_height = (bounds.height / content_height) * track_height;
//! let thumb_height = raw_thumb_height
//!     .max(SCROLLBAR_THUMB_MIN_HEIGHT)   // floor (24.0)
//!     .min(track_rect.size.height);      // ceiling (track height)
//! ```
//!
//! The thumb is painted via `ctx.painter.fill_rrect(thumb_rect, ...)`
//! in `paint_scrollbar` (~:578); the track is painted first
//! (`fill_rrect(track_rect, ...)`, ~:574) at the full viewport height.
//! Both are at the right-edge 12px strip.
//!
//! # MEANINGFUL (band-aid-immune) ASSERTIONS
//!
//! With the viewport FIXED at 400px and content varied:
//!
//!   1. PROPORTIONALITY (the unasserted ratio math): content 800 →
//!      thumb ≈ 400²/800 = 200; content 1600 → thumb ≈ 400²/1600 = 100.
//!      The taller-content thumb is STRICTLY SHORTER. If the ratio term
//!      were dropped (thumb pinned to a constant, or to the track
//!      height), these two would be EQUAL and the strict-less-than flips
//!      RED. Both intermediate heights are well above the 24px floor, so
//!      the strict inequality is a real probe of the ratio — not a
//!      floor-equality artefact.
//!   2. FLOOR CLAMP: content 100000 → raw thumb ≈ 1.6px, clamped UP to
//!      the SCROLLBAR_THUMB_MIN_HEIGHT floor. The painted thumb height
//!      is therefore strictly GREATER than its raw proportional value
//!      (≈1.6) — proving the `.max(floor)` clamp fires. It is also
//!      strictly shorter than the content-800 thumb (monotone direction
//!      preserved through the clamp).
//!   3. BOUNDS: every painted thumb height is >= the content-100000
//!      floored height (the observed floor) and <= the track height
//!      (== viewport == 400). The thumb never exceeds the track and
//!      never collapses below the grab floor.
//!
//! The floor constant (24.0) is INTERNAL to scroll.rs; rather than
//! re-encode it, this probe DERIVES the floor empirically from the
//! content-100000 case (whose raw proportional height ≈1.6 is far below
//! any plausible floor) and asserts the other cases against that
//! observed value. This keeps the probe coupled to the OBSERVABLE thumb
//! geometry, not to a private constant.
//!
//! GREEN if the proportionality + clamp behave as documented; a FAILURE
//! surfaces a NEW bug (kept honest — not fixed, not weakened, no
//! `#[ignore]`).
//!
//! # DEDUP
//!
//! `seam_p3_7_10_scrollarea_thumb_roi_pixel.rs` pins a SINGLE
//! fixed-geometry thumb ROI (content 1000 / viewport 100, floored) and
//! asserts only its COLOR band — it never varies content_height, so the
//! thumb-height-vs-content ratio is entirely unasserted. The other
//! `seam_p3_7_10_scrollarea_*` tests cover offset reactivity, theme
//! stability, controller lifecycle, and a11y — none extract the painted
//! thumb RECT height across two content sizes. `probe_p413_layout_
//! scrollarea_register.rs` covers controller registration, not thumb
//! geometry. This is the first test to witness the proportionality
//! relationship.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{mock::MockPainter, paint_solid_color};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::scroll_area;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, PaintCall};

/// Fixed viewport (== track) height. Chosen large enough that the
/// proportional thumb heights for the two comparison cases stay well
/// above the min-height floor, so the proportionality assertion is a
/// real probe of the ratio math (not a floor-equality artefact).
const VIEWPORT_H: f32 = 400.0;
const VIEWPORT_W: f32 = 300.0;

/// Leaf child that reports a FIXED height regardless of constraints.
/// `ScrollArea::layout` lays the child out with `max.height = INFINITY`
/// and records the child's reported size as the controller's
/// `content_size` — so this height becomes the scroll content_height
/// that drives the thumb ratio.
struct FixedHeightChild {
    height: f32,
}

impl Renderable for FixedHeightChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}

impl Widget for FixedHeightChild {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: VIEWPORT_W,
            height: self.height,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedHeightChild"
    }
}

/// Drive a fresh `ScrollArea` with a child of the given content height
/// through layout (populates `content_size`) then paint into a
/// `MockPainter`, and return the painted THUMB rect's height.
///
/// The scrollbar is visible immediately after `build()` (the autohide
/// window is armed to `now + 2s` in the constructor), so a synchronous
/// paint emits both the track and the thumb `fill_rrect`.
fn painted_thumb_height(content_height: f32, raw: u64) -> f32 {
    // hscroll-D1 (§3.9) arena-path migration: drive the REAL runtime
    // layout + paint. The scrollbar overlay (track + thumb fill_rrect) is
    // emitted by `paint_over_children` after the child recursion, captured
    // by the MockPainter. A fresh `build()` arms the visibility window.
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let area = runtime.scope_run(|| {
        scroll_area(FixedHeightChild {
            height: content_height,
        })
    });
    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);

    let mut painter = MockPainter::new();
    runtime.layout(Size {
        width: VIEWPORT_W,
        height: VIEWPORT_H,
    });
    runtime.paint(&mut painter);

    extract_thumb_height(&painter, content_height)
}

/// Identify the THUMB among the scrollbar's two `FillRrect` calls and
/// return its height.
///
/// `paint_scrollbar` emits exactly two right-edge `fill_rrect`s: the
/// TRACK (full viewport height == VIEWPORT_H) first, then the THUMB
/// (proportional height <= track). We identify the track as the
/// right-edge FillRrect whose height equals the viewport, and the thumb
/// as the OTHER right-edge FillRrect. We additionally cross-check that
/// the thumb's fill alpha is the denser of the two (the thumb is painted
/// in `defaults::scroll_thumb` at 0x78, the track in `defaults::scroll_track`
/// at 0x0F)
/// so a future reorder of the two paints cannot silently swap them.
fn extract_thumb_height(painter: &MockPainter, content_height: f32) -> f32 {
    // Collect right-edge FillRrect calls (the scrollbar strip lives at
    // x = viewport_width - 12, width 12).
    let strip_x = VIEWPORT_W - 12.0;
    let mut rrects: Vec<(Rect, Color)> = Vec::new();
    for c in &painter.calls {
        if let PaintCall::FillRrect { rect, paint, .. } = c {
            // Only the right-edge scrollbar strip (skip any child rrects).
            if (rect.origin.x - strip_x).abs() < 0.5 {
                let col = paint_solid_color(paint).unwrap_or_else(|| {
                    panic!("scrollbar FillRrect must use Paint::Solid; got {paint:?}")
                });
                rrects.push((*rect, col));
            }
        }
    }

    assert_eq!(
        rrects.len(),
        2,
        "expected exactly TWO right-edge scrollbar FillRrect calls (track + \
         thumb) for content_height={content_height}; got {}: {:#?}",
        rrects.len(),
        rrects
    );

    // The track has height == the full viewport; the thumb is the other.
    let track_idx = rrects
        .iter()
        .position(|(r, _)| (r.size.height - VIEWPORT_H).abs() < 0.5);
    let track_idx = track_idx.unwrap_or_else(|| {
        panic!(
            "no scrollbar FillRrect has the full-viewport track height \
             ({VIEWPORT_H}); rects = {rrects:#?}"
        )
    });
    let thumb_idx = 1 - track_idx;
    let (thumb_rect, thumb_color) = rrects[thumb_idx];
    let (_, track_color) = rrects[track_idx];

    // Cross-check: the thumb is the DENSER fill (higher alpha) — guards
    // against a silent track/thumb swap if the paint order ever flips.
    assert!(
        thumb_color.a() > track_color.a(),
        "the FillRrect identified as the THUMB (height={}) must be the \
         denser fill (alpha {}) than the TRACK (alpha {}); a swap would \
         invalidate the height comparison",
        thumb_rect.size.height,
        thumb_color.a(),
        track_color.a()
    );

    thumb_rect.size.height
}

#[test]
fn thumb_height_is_inversely_proportional_to_content_and_floored() {
    let (h_small, h_large, h_huge) = on_main(|| {
        // viewport 400 / content 800  → thumb ≈ 200
        let small_content = painted_thumb_height(800.0, 0xD1_7B_01);
        // viewport 400 / content 1600 → thumb ≈ 100 (more content, shorter)
        let large_content = painted_thumb_height(1600.0, 0xD1_7B_02);
        // viewport 400 / content 100000 → raw ≈ 1.6 → floored
        let huge_content = painted_thumb_height(100_000.0, 0xD1_7B_03);
        (small_content, large_content, huge_content)
    });

    // ── (3) BOUNDS — every thumb fits within [floor, track]. ──────────
    // The huge-content case's raw proportional height is ≈1.6px (far
    // below any plausible grab floor), so its observed height IS the
    // floor — derive it empirically rather than re-encoding the private
    // SCROLLBAR_THUMB_MIN_HEIGHT constant.
    let observed_floor = h_huge;
    assert!(
        observed_floor > 1.6 + 1.0,
        "content-100000 thumb height {observed_floor} should be the \
         clamped floor, strictly ABOVE its raw proportional value \
         (≈1.6); the `.max(floor)` clamp did not fire"
    );
    assert!(
        observed_floor <= VIEWPORT_H,
        "floored thumb height {observed_floor} must not exceed the track \
         height ({VIEWPORT_H})"
    );

    for (label, h) in [("content-800", h_small), ("content-1600", h_large)] {
        assert!(
            h >= observed_floor - 0.5,
            "{label} thumb height {h} fell below the observed min-height \
             floor {observed_floor}"
        );
        assert!(
            h <= VIEWPORT_H + 0.5,
            "{label} thumb height {h} exceeded the track height {VIEWPORT_H}"
        );
    }

    // ── (1) PROPORTIONALITY — more content yields a STRICTLY shorter ──
    //        thumb (both above the floor, so the ratio term governs).
    assert!(
        h_small > h_large + 1.0,
        "proportionality FAILED: content 800 thumb ({h_small}) must be \
         STRICTLY taller than content 1600 thumb ({h_large}) — more \
         content → shorter thumb. If the ratio term were dropped these \
         would be equal."
    );

    // Sanity that both are above the floor (so (1) is not a floor artefact).
    assert!(
        h_small > observed_floor + 1.0 && h_large > observed_floor + 1.0,
        "both comparison thumbs (small={h_small}, large={h_large}) must be \
         ABOVE the floor ({observed_floor}) for the proportionality check \
         to probe the ratio rather than the clamp"
    );

    // Quantitative direction-check against the exact ratio model
    // (track == viewport == 400): expect ≈200 and ≈100. Generous
    // tolerance absorbs the pill-radius / float rounding; the load-
    // bearing property is the 2:1 ratio direction, not exact pixels.
    let expect_small = VIEWPORT_H * VIEWPORT_H / 800.0; // 200
    let expect_large = VIEWPORT_H * VIEWPORT_H / 1600.0; // 100
    assert!(
        (h_small - expect_small).abs() <= expect_small * 0.25,
        "content-800 thumb {h_small} not within 25% of the modeled \
         proportional height {expect_small}"
    );
    assert!(
        (h_large - expect_large).abs() <= expect_large * 0.25,
        "content-1600 thumb {h_large} not within 25% of the modeled \
         proportional height {expect_large}"
    );

    // ── (2) FLOOR CLAMP preserves monotone direction. ────────────────
    assert!(
        h_small > h_huge && h_large > h_huge,
        "the floored huge-content thumb ({h_huge}) must be no taller than \
         the proportional thumbs (small={h_small}, large={h_large}); the \
         clamp must not invert the more-content→shorter direction"
    );
}
