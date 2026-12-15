//! **P4.13 COVERAGE PROBE [layout/paint] — ScrollArea scrollbar THUMB
//! position is PROPORTIONAL to the scroll offset.**
//!
//! POSITIVE-PATH / CORRECTNESS focus. Proves the painted thumb rect
//! tracks the offset down to the observable overlay geometry, not just
//! that the thumb is *some* color (already pinned) or that the *child*
//! translates (already pinned).
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/scroll.rs` `scrollbar_geometry`
//! (~:586-633, private) computes:
//!
//! ```text
//! thumb_travel = track_height - thumb_height
//! scroll_ratio = (offset_y / max_offset_y).clamp(0, 1)
//! thumb_y      = track.origin.y + scroll_ratio * thumb_travel
//! ```
//!
//! and `paint_scrollbar` (~:520-580) paints the **track first**, then
//! the **thumb**, both via `fill_rrect`. So the 2nd `fill_rrect` of a
//! paint pass is the thumb rect. We observe the private geometry only
//! through that painted overlay.
//!
//! # What this asserts (meaningful, band-aid-immune)
//!
//! Paint the SAME area at three offsets — 0, max/2, max — into a
//! recording painter and capture the thumb rect each pass:
//!
//!   1. **Monotonic**: `thumb_y(0) < thumb_y(max/2) < thumb_y(max)`
//!      (strictly increasing — the thumb actually MOVES with offset).
//!   2. **Top pin**: at offset 0, `thumb_y == bounds.origin.y` (track
//!      top — thumb is flush with the top of the strip).
//!   3. **Bottom pin**: at offset max, `thumb_y + thumb_h ==
//!      bounds.origin.y + bounds.height` (track bottom — the thumb's
//!      bottom edge is flush with the bottom of the strip).
//!   4. **Midpoint pin** (geometric sanity, not vacuous): at offset
//!      max/2 the thumb sits at the geometric center of its travel:
//!      `thumb_y(max/2) == top + travel/2`.
//!
//! A regression that ignored offset (thumb stuck at top), inverted the
//! mapping, or dropped the `thumb_travel` term would fail (1)/(2)/(3).
//!
//! # Non-vacuity
//!
//! The thumb height is clamped to `SCROLLBAR_THUMB_MIN_HEIGHT` (24) and
//! is STRICTLY LESS than the track height (100) for this 50×-oversized
//! content, so `thumb_travel > 0` and the three thumb positions are
//! genuinely distinct (not all pinned to a degenerate zero-travel
//! point). The probe asserts `travel > 0` up front as a guard.
//!
//! # DEDUP
//!
//! * `seam_p3_7_10_scrollarea_thumb_roi_pixel.rs` pins the thumb ROI
//!   COLOR band at the DEFAULT offset (0) only.
//! * `seam_p4_2_0c_scrollbar_paint_body_samples_dark_theme` +
//!   `..._thumb_theme_stable` pin COLOR across themes.
//! * `scroll_area_basics` / `seam_p3_7_10_scrollarea_offset_reactivity`
//!   assert the CHILD translation (`-offset_y`), NOT the thumb.
//!
//! No existing test asserts the thumb origin.y moves with offset. This
//! is the first thumb-vs-offset PROPORTIONALITY witness.
//!
//! POSITIVE-PATH: the contract HOLDS → GREEN. If it FAILS, a new bug in
//! the thumb mapping is surfaced (record RED, do not fix).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;
use openapp_paint::test_support::mock::{MockPainter, PaintCall, Recorded};

const SURFACE: Size = Size {
    width: 400.0,
    height: 400.0,
};

/// Root that places its single child (the ScrollArea) at a FIXED sub-rect
/// via `structural_placement` (so the witness can pin a viewport whose
/// origin ≠ (0,0)). Mirrors the `Root` in the hscroll-D1 pixel witnesses.
struct PlacingRoot {
    sizing: LayoutStyle,
    child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}

impl PlacingRoot {
    fn new(
        child: Box<dyn Widget>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(SURFACE.width))
                .with_height(Dimension::Px(SURFACE.height)),
            child_rect: rect,
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}

impl Renderable for PlacingRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PlacingRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PlacingRoot"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, self.child_rect))
                .collect(),
        ))
    }
}

// ─── Test child — a tall opaque block (50× the viewport height) ───────

struct PaintedChild {
    height: f32,
}

impl Renderable for PaintedChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}

impl Widget for PaintedChild {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 200.0,
            height: self.height,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PaintedChild"
    }
}

// ─── Helper — layout + paint at a given offset, return the thumb rect ──

/// Paints a fresh ScrollArea (content_height=5000) into a 200×100
/// viewport at `offset_y` and returns `(track_rect, thumb_rect)` read
/// from the recorded `fill_rrect` ops (track first, thumb second).
fn paint_and_collect_thumb(
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    content_height: f32,
    offset_y: f32,
    raw: u64,
) -> (Rect, Rect) {
    // Direct write — bypass clamping methods; the paint-time `scroll_offset`
    // clamp applies.
    let controller = ScrollController::new();
    controller.offset_for_test_set(openapp_geo::space::Point::new(
        // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
        0.0, offset_y,
    ));

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let area = runtime.scope_run(|| {
        scroll_area(PaintedChild {
            height: content_height,
        })
        .with_controller(controller)
    });
    // Place the ScrollArea at the requested sub-rect (origin ≠ 0) via a
    // structural-placement Root, then drive the REAL arena layout + paint.
    let root = PlacingRoot::new(Box::new(area) as Box<dyn Widget>, bounds);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let mut painter = MockPainter::new();
    runtime.layout(SURFACE);
    runtime.paint(&mut painter);

    // The scrollbar overlay emits exactly two right-edge fill_rrects (track
    // first, thumb second) via `paint_over_children`.
    let rrects: Vec<Rect> = painter
        .ordered()
        .iter()
        .filter_map(|op| match op {
            Recorded::Call(PaintCall::FillRrect {
                rect: r, radius: _, ..
            }) => Some(*r),
            _ => None,
        })
        .collect();
    assert!(
        rrects.len() >= 2,
        "expected at least 2 fill_rrect ops (track + thumb), got {}: {:?}. \
         The scrollbar overlay must be painted (content {} >> viewport {}).",
        rrects.len(),
        rrects,
        content_height,
        bounds.size.height
    );
    let track = rrects[0];
    let thumb = rrects[1];
    (track, thumb)
}

// ─── The probe ────────────────────────────────────────────────────────

#[test]
fn scrollbar_thumb_y_is_proportional_to_offset() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(10.0, 20.0),
                size: Size {
                    width: 200.0,
                    height: 100.0,
                },
            };
            // 50× the viewport height → tiny thumb (clamped to min 24).
            let content_height = 5000.0_f32;
            let max_offset_y = (content_height - bounds.size.height).max(0.0); // 4900
            assert!(
                max_offset_y > 0.0,
                "test setup: content must exceed viewport"
            );

            let (track0, thumb0) = paint_and_collect_thumb(bounds, content_height, 0.0, 0xD1_7C_01);
            let (track_mid, thumb_mid) =
                paint_and_collect_thumb(bounds, content_height, max_offset_y / 2.0, 0xD1_7C_02);
            let (track_max, thumb_max) =
                paint_and_collect_thumb(bounds, content_height, max_offset_y, 0xD1_7C_03);

            // Track geometry must be stable across passes (offset does
            // not move the track) and span the full viewport height.
            let track_top = bounds.origin.y;
            let track_bottom = bounds.origin.y + bounds.size.height;
            for (label, t) in [("0", track0), ("mid", track_mid), ("max", track_max)] {
                assert_eq!(
                    t.origin.y, track_top,
                    "track top must be bounds.origin.y at offset {label}: {t:?}"
                );
                assert_eq!(
                    t.origin.y + t.size.height,
                    track_bottom,
                    "track bottom must be bounds bottom at offset {label}: {t:?}"
                );
            }

            // ── Non-vacuity guard: thumb travel must be POSITIVE so the
            //    three positions are genuinely distinct (not a
            //    degenerate zero-travel artefact). thumb_h < track_h.
            let thumb_h = thumb0.size.height;
            let travel = track0.size.height - thumb_h;
            assert!(
                thumb_h > 0.0 && thumb_h < track0.size.height,
                "thumb must be a real sub-span of the track (h={thumb_h}, track_h={})",
                track0.size.height
            );
            assert!(
                travel > 0.0,
                "thumb travel must be positive for distinct positions (travel={travel})"
            );
            // Thumb height is offset-invariant.
            assert_eq!(thumb_mid.size.height, thumb_h, "thumb height stable at mid");
            assert_eq!(thumb_max.size.height, thumb_h, "thumb height stable at max");

            // ── (1) MONOTONIC: thumb_y strictly increases with offset.
            assert!(
                thumb0.origin.y < thumb_mid.origin.y,
                "thumb must move DOWN from offset 0 → max/2: {} !< {}",
                thumb0.origin.y,
                thumb_mid.origin.y
            );
            assert!(
                thumb_mid.origin.y < thumb_max.origin.y,
                "thumb must move DOWN from offset max/2 → max: {} !< {}",
                thumb_mid.origin.y,
                thumb_max.origin.y
            );

            // ── (2) TOP PIN: at offset 0 the thumb is flush with the
            //    track top.
            assert_eq!(
                thumb0.origin.y, track_top,
                "at offset 0 thumb top must pin to track top ({track_top}): {thumb0:?}"
            );

            // ── (3) BOTTOM PIN: at offset max the thumb's BOTTOM edge
            //    is flush with the track bottom.
            let thumb_max_bottom = thumb_max.origin.y + thumb_max.size.height;
            assert_eq!(
                thumb_max_bottom, track_bottom,
                "at offset max thumb bottom must pin to track bottom ({track_bottom}): \
                 {thumb_max:?}"
            );

            // ── (4) MIDPOINT: offset max/2 → thumb at center of travel
            //    (ratio 0.5 × travel from the top). Exact f32 since
            //    travel = 76.0 and 76/2 = 38.0 are representable.
            let expected_mid_y = track_top + travel * 0.5;
            assert_eq!(
                thumb_mid.origin.y, expected_mid_y,
                "at offset max/2 thumb must sit at travel midpoint ({expected_mid_y}): \
                 {thumb_mid:?}"
            );

            // The thumb's x/width pin to the track strip (right edge),
            // independent of offset — a final structural sanity.
            assert_eq!(thumb0.origin.x, track0.origin.x, "thumb x == track x");
            assert_eq!(
                thumb0.size.width, track0.size.width,
                "thumb width == track width"
            );
        });
    });
}
