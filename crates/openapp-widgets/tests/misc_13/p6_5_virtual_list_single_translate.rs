//! **INTENTIONAL RED — phase6.5-devtools-scroll p6-5-01.**
//!
//! EXPECTED TO FAIL until phase6.5-devtools-scroll card **p6-5-01**
//! (VirtualList `parent_offset_windowing` mode + the wrapping ScrollArea's
//! single runtime translate) lands.
//!
//! Gap (re-derived against HEAD `f6be93df7`):
//!   - `crates/openapp-widgets/src/virtual_list/widget.rs:327` — `paint()`
//!     bakes the scroll offset into each row origin
//!     (`row_top = bounds.origin.y + i*row_h - oy`): the VirtualList
//!     SELF-translates from its own (shared) controller offset.
//!   - `crates/openapp-widget/src/runtime.rs:10860-10881` — the wrapping
//!     `ScrollArea` declares a `scroll_offset()`, so `paint_subtree` ALSO
//!     applies `translate(-off)` to the whole content subtree.
//!   - A naive `scroll_area(virtual_list(..).scroll(c)).with_controller(c)`
//!     therefore DOUBLE-translates by the SAME shared offset: the visible
//!     window lands at content-absolute-Y `−oy` (self) then `−oy` again
//!     (runtime) = `−2·oy`. At a one-row offset the first visible row paints
//!     a FULL row ABOVE the viewport top (off-screen).
//!
//! The fix (p6-5-01) is the single-translate mechanism (iii): a VirtualList
//! `parent_offset_windowing(true)` mode that KEEPS the offset-driven window
//! SELECT (`first_visible = (oy/row_h).floor()`, widget.rs:305) but computes
//! the row origin WITHOUT the offset subtraction
//! (`row_top = bounds.origin.y + i*row_h`, dropping `− oy` at :327); the
//! wrapping ScrollArea then performs the ONE runtime translate(−off). One
//! offset, one translate → the first visible row lands at the viewport top.
//!
//! ## What this pins (band-aid-immune — a captured DEVICE-space painted Rect)
//!
//! This DRIVES the PRODUCTION compose path: it mounts
//! `scroll_area(<VirtualList in a definite-width host>).with_controller(c)`
//! connected in a `Runtime`, where the list is
//! `virtual_list(model, row).row_height(20).scroll(c)
//! .parent_offset_windowing(true)` over an N-row model whose content (`N*20`)
//! exceeds the viewport. It then dispatches a REAL `UiEvent::Scroll`
//! (`delta_y = ROW_H`) over the area through `Runtime::tick` — the production
//! frame that runs the ScrollArea wheel handler → `controller.scroll_by` →
//! repaint → the runtime's single scroll `translate(−off)` (runtime.rs:10880).
//! The observable is a REAL captured painted rect: a transform-tracking
//! recording painter ([`TranslateTrackingPainter`]) composes EVERY `translate`
//! on the paint stack (so it sees BOTH the runtime translate AND any
//! VirtualList self-translate) and records each row's `fill_rect` in **device
//! space**.
//!
//! A `WidthHost` gives the scroll content a definite width: the ScrollArea
//! solves its content root `MaxContent × MaxContent` and `VirtualList`
//! reports `width.unwrap_or(0.0)`, so a BARE list would collapse to zero width
//! and the runtime's `skip_self` damage filter would skip its paint (no rows).
//! That is orthogonal to the Y-translate; the host pins it so the rows paint.
//!
//! After a warm layout+paint (so the production wiring writes the controller's
//! `content_size` + `viewport_size`) and the one-row wheel scroll, the witness
//! asserts the first visible row's DEVICE Y:
//!   - EQUALS `viewport_top` (the single-translate landing) — NOT a return
//!     value, trace, or `NextWake` proxy, but the actual painted pixel rect
//!     origin the recording painter captured; AND
//!   - is NOT `<= viewport_top − ROW_H` (the double-translate landing at
//!     `−2·oy`, a full row above the viewport).
//!
//! ## Why RED-for-the-right-reason at HEAD, greenable by p6-5-01
//!
//! `parent_offset_windowing` does NOT exist on `VirtualList` yet (grep:
//! ZERO hits in `crates/`), so this file is a downstream-assertion RED whose
//! compile-RED is made HONEST by the source_presence twin
//! (`spec_red_p6_5_virtual_list_parent_offset_api.rs`), which reads the
//! widget source and asserts the exact spec'd
//! `pub fn parent_offset_windowing(mut self, enabled: bool) -> Self`
//! signature. The downstream assertion is itself proven NON-VACUOUS: with the
//! flag-less mount (today's default self-translate), the same harness captures
//! the first visible row at device Y `viewport_top − ROW_H` (the
//! double-translate), failing assertion (A) at the genuine downstream check.
//! When p6-5-01 lands the builder + the no-self-translate arm, this file
//! COMPILES and the device-Y assertion GREENS (the single translate lands the
//! row at the viewport top).
//!
//! ## AP#18 revert-replay
//!
//! Restoring the `− oy` self-translate at `virtual_list/widget.rs:327` (under
//! the `parent_offset_windowing(true)` arm) re-introduces the double-translate:
//! the captured device Y drops by a SECOND `ROW_H` to `viewport_top − ROW_H`
//! and BOTH assertions re-RED. Do NOT weaken, `#[ignore]`, invert, or delete
//! this witness to make it pass — only the genuine p6-5-01 wiring may green it.
//!
//! Registry: docs/build/phase6.5-devtools-scroll/INDEX.md.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets \
//!   --test p6_5_virtual_list_single_translate
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_model::RangeModel;
use openapp_paint::{Color, Image, Paint, Paragraph, Path, Shadow, Stroke};
use openapp_platform::{Modifiers, WindowId};
use openapp_signals::SignalScope;
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, UiEvent, Widget, WidgetArena,
};
use openapp_widgets::{scroll_area, virtual_list, ScrollController, ScrollbarMode};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Fixture constants ──────────────────────────────────────────────────────

/// Fixed per-row height (the witness's offset quantum).
const ROW_H: f32 = 20.0;
/// Rows in the backing model — its content (`N*ROW_H = 2000`px) far exceeds
/// the viewport (so the area is genuinely scrollable and the offset clamp
/// preserves a one-row scroll).
const N: usize = 100;
/// The whole window surface.
const SURF: f32 = 400.0;
const SURFACE: Size = Size {
    width: SURF,
    height: SURF,
};
/// The ScrollArea viewport sub-rect placed by the `Root` wrapper. Pin a
/// non-zero TOP so "viewport top" is a distinct, load-bearing value (a
/// double-translate that lands the row at `viewport_top − ROW_H` is clearly
/// distinguishable from the single-translate `viewport_top`).
const VP_TOP: f32 = 40.0;
const VP_LEFT: f32 = 0.0;
const VP_W: f32 = 300.0;
const VP_H: f32 = 200.0; // 10 rows visible (< N rows → genuinely scrollable)

/// A tiny leaf row widget: fills its WHOLE bounds so the recording painter
/// captures the row's device-space rect. The row's `fill_rect(bounds)` Y is
/// exactly the painted row top (after every translate on the stack).
struct SpyRow;
impl Renderable for SpyRow {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0x10, 0x10, 0x10, 0xFF)));
    }
}
impl Widget for SpyRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// ── WidthHost: gives the VirtualList a DEFINITE width inside the ScrollArea ──
//
// The ScrollArea solves its content root `MaxContent × MaxContent` (the
// cross-axis `viewport_width` pin was RETIRED in the hscroll-D1 §3.9 layout
// fix — `shadow.rs::solve`). `VirtualList::measure_context` reports
// `width.unwrap_or(0.0)`, so a BARE `virtual_list` as the scroll content
// collapses to a ZERO-width box → the runtime's `skip_self` damage filter
// (runtime.rs:10594, `rect_window.intersects(damage)` on a zero-area rect is
// false) skips its paint body and NO rows paint. That is orthogonal to the
// Y-translate this witness measures, so the host pins the content a definite
// `VP_W` width (and the full content height so the area is scrollable). The
// VirtualList is `WidthHost`'s only arena child, filling it — the runtime
// scroll translate still recurses through the host into the VirtualList, so
// the double-translate composition is preserved exactly.
struct WidthHost {
    w: f32,
    h: f32,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl WidthHost {
    fn new(child: Box<dyn Widget>, w: f32, h: f32) -> Self {
        Self {
            w,
            h,
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for WidthHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for WidthHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "WidthHost"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.w, self.h);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Fixed(Size {
                width: self.w,
                height: self.h,
            }),
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own: Size,
        _kids: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(
            StructuralPlacement::new(
                self.ids
                    .iter()
                    .map(|&id| {
                        StructuralChildPlacement::new(
                            id,
                            openapp_geo::space::Rect::<openapp_geo::space::Local> {
                                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                                    0.0, 0.0,
                                ),
                                size: Size {
                                    width: self.w,
                                    height: self.h,
                                },
                            },
                        )
                    })
                    .collect(),
            )
            .with_own_size(Size {
                width: self.w,
                height: self.h,
            }),
        )
    }
}

// ── Root wrapper: places the ScrollArea viewport at a FIXED sub-rect ────────
//
// Mirrors the proven connected-mount `Root` in
// `hscroll_d1_clip_to_viewport_pixel.rs`: a structural container that places
// its single child (the ScrollArea) at `child_rect` via the offset-free
// `structural_placement` post-solve hook, so the ScrollArea's viewport origin
// is the deterministic `(VP_LEFT, VP_TOP)` and its size is `VP_W × VP_H`.
struct Root {
    sizing: LayoutStyle,
    child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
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
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        for child in drained {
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

// ── Transform-tracking recording painter ───────────────────────────────────
//
// `MockPainter` records `translate` as an opaque `PaintCall::Other` and does
// NOT compose a cumulative transform, so the rects it captures are in the
// caller's LOCAL space — it cannot observe the runtime's scroll
// `translate(−off)`. This painter maintains a cumulative Y translation with a
// save/restore stack (exactly the runtime's `save → clip → translate → recurse
// → restore` quartet) and records every `fill_rect` in DEVICE space
// (`rect.origin.y + cumulative_dy`). That composition is the whole point:
// the double-translate (VirtualList self-translate STACKED UNDER the runtime
// translate) shows up as a row Y shifted by `−2·oy` instead of `−oy`.
struct TranslateTrackingPainter {
    /// Cumulative device-space translation (`dy` is the load-bearing axis;
    /// `dx` tracked for completeness).
    dx: f32,
    dy: f32,
    /// LIFO stack of (dx, dy) saved at each `save()` and restored at
    /// `restore()` — mirrors the canvas matrix stack.
    stack: Vec<(f32, f32)>,
    /// Device-space `fill_rect` rects captured in paint order.
    fills: Vec<Rect>,
}
impl TranslateTrackingPainter {
    fn new() -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            stack: Vec::new(),
            fills: Vec::new(),
        }
    }
}
impl openapp_paint::PainterSealForTest for TranslateTrackingPainter {}
impl openapp_paint::Painter for TranslateTrackingPainter {
    fn save(&mut self) {
        self.stack.push((self.dx, self.dy));
    }
    fn restore(&mut self) {
        if let Some((dx, dy)) = self.stack.pop() {
            self.dx = dx;
            self.dy = dy;
        }
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        self.dx += dx;
        self.dy += dy;
    }
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _paint: &Paint,
    ) {
        // Record in DEVICE space (compose the cumulative translate).
        self.fills.push(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(
                rect.origin.x + self.dx,
                rect.origin.y + self.dy,
            ),
            size: rect.size,
        });
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

/// The device-space row rects whose top falls within (or one row above) the
/// viewport band — the painted visible window. Returned in paint (content-
/// index) order.
fn captured_row_rects(painter: &TranslateTrackingPainter) -> Vec<Rect> {
    // Every SpyRow fill is a real row rect (the Root/ScrollArea bodies paint
    // no `fill_rect`). Each is `VP_W × ROW_H` (the row width matches the
    // viewport width, the row height is ROW_H), which distinguishes rows from
    // any incidental fill.
    painter
        .fills
        .iter()
        .filter(|r| (r.size.height - ROW_H).abs() < 0.5)
        .copied()
        .collect()
}

#[test]
fn virtual_list_in_scroll_area_single_translates_first_visible_row_to_viewport_top() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // SHARED controller: the VirtualList windows from it AND the
            // ScrollArea translates from it — the same offset signal.
            let c = ScrollController::new();

            // RangeModel(0..N): `item(i) == i`, so the produced value IS the
            // content index (the canonical paint-only model the sibling
            // window witness uses).
            let list = virtual_list(RangeModel::new(0..N), |_value: &usize, _| SpyRow)
                .row_height(ROW_H)
                .scroll(c.clone())
                // RED today: this builder does not exist yet. The
                // source_presence twin pins its spec'd signature so the
                // compile-RED is honest; p6-5-01 lands it (drops the `− oy`
                // self-translate at virtual_list/widget.rs:327).
                .parent_offset_windowing(true);
            // The scroll content gets a DEFINITE width (the MaxContent
            // content-root solve would otherwise collapse the bare
            // VirtualList to 0 width → no rows paint; see `WidthHost`).
            let host = WidthHost::new(Box::new(list) as Box<dyn Widget>, VP_W, N as f32 * ROW_H);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x65001).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(host)
                    .with_controller(c.clone())
                    .show_scrollbar(ScrollbarMode::Auto)
            });

            let root = Root::new(
                Box::new(area) as Box<dyn Widget>,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(VP_LEFT, VP_TOP),
                    size: Size {
                        width: VP_W,
                        height: VP_H,
                    },
                },
            );

            runtime.set_theme(ComputedStyle::root_default());
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // ── Frame 1: layout + paint at offset 0. This lets the
            //    production wiring COMMIT the controller's content_size
            //    (layout) and viewport_size (paint), so the offset clamp is
            //    well-defined for frame 2. ───────────────────────────────────
            runtime.layout(SURFACE);
            {
                let mut warm = TranslateTrackingPainter::new();
                runtime.paint(&mut warm);
            }

            // Vacuity guard: the production layout/paint must have committed a
            // genuinely-scrollable content extent (content height > viewport
            // height) so a one-row offset SURVIVES the clamp. Otherwise the
            // offset would clamp to 0 and the "single vs double translate"
            // distinction would be vacuous (both land at viewport_top).
            let content = c.content_size_signal().get();
            let viewport = c.viewport_size_signal().get();
            assert!(
                content.height > viewport.height + ROW_H && viewport.height > 0.0,
                "vacuity: the connected ScrollArea(VirtualList) must commit a \
                 content height ({}) exceeding the viewport height ({}) by at \
                 least one row, so a one-row scroll is not clamped away. If \
                 this fails the witness is not yet measuring the translate.",
                content.height,
                viewport.height,
            );

            // ── Frame 2: dispatch a REAL wheel scroll (delta_y = ONE row) over
            //    the area through `tick`, capturing the repaint into the
            //    transform-tracking painter. `tick` runs the full production
            //    frame: hit-test → the ScrollArea's `UiEvent::Scroll` wheel arm
            //    (`scroll.rs:1099`) → `controller.scroll_by` (the SHARED offset
            //    advances by one row) → damage/repaint → the runtime's single
            //    scroll `translate(−off)` (runtime.rs:10880) over the subtree.
            //    This is the truest end-to-end driver (a real wheel, not a
            //    direct offset poke). ─────────────────────────────────────────
            let mut painter = TranslateTrackingPainter::new();
            runtime.tick(
                &[UiEvent::Scroll {
                    phase: openapp_platform::ScrollPhase::Moved,
                    // A point inside the viewport sub-rect (VP_LEFT..VP_LEFT+VP_W,
                    // VP_TOP..VP_TOP+VP_H) so the hit-test lands on the area.
                    pos: openapp_geo::space::Point::new(VP_LEFT + VP_W / 2.0, VP_TOP + VP_H / 2.0),
                    delta_x: 0.0,
                    delta_y: ROW_H,
                    modifiers: Modifiers::NONE,
                }],
                SURFACE,
                &mut painter,
            );

            // The wheel must have advanced the SHARED offset by exactly one row
            // (the clamp keeps it — content height ≫ viewport). If this is 0 the
            // wheel never reached the controller and the translate test below is
            // vacuous.
            let scrolled = c.offset_signal().get();
            assert!(
                (scrolled.y - ROW_H).abs() < 0.5,
                "fixture: the wheel scroll must advance the shared controller \
                 offset by one row (got offset.y {}, expected {ROW_H}). A zero \
                 offset means the wheel never reached the ScrollArea handler.",
                scrolled.y,
            );

            let rows = captured_row_rects(&painter);
            assert!(
                !rows.is_empty(),
                "fixture/vacuity: the VirtualList must paint its visible row \
                 window (≥1 SpyRow fill_rect) on the scrolled frame; captured \
                 {} total fills, {} row-sized.",
                painter.fills.len(),
                rows.len(),
            );

            // At offset = ROW_H, the first visible content row is index 1 (the
            // window select is `first_visible = floor(oy/ROW_H) = 1`). The
            // FIRST row the VirtualList paints is therefore content index 1,
            // and — under the SINGLE translate — it must land at the viewport
            // TOP (device Y == VP_TOP):
            //   row_top(local) = bounds.origin.y + first_visible*ROW_H
            //                  = VP_TOP + 1*ROW_H            (no `− oy`)
            //   device Y       = row_top − oy (the ONE runtime translate)
            //                  = VP_TOP + ROW_H − ROW_H = VP_TOP.
            //
            // Under the DOUBLE translate (today's bug) the VirtualList ALSO
            // subtracts oy at widget.rs:327, so:
            //   row_top(local) = VP_TOP + 1*ROW_H − ROW_H = VP_TOP
            //   device Y       = VP_TOP − ROW_H   (a FULL row above the top).
            let first_row = rows[0];
            let first_device_y = first_row.origin.y;

            // (A) The single-translate landing: the first visible row's
            //     captured DEVICE Y is the viewport top.
            assert!(
                (first_device_y - VP_TOP).abs() < 0.5,
                "SINGLE-TRANSLATE: the first visible VirtualList row must paint \
                 at the viewport top (device Y == {VP_TOP}), but the recording \
                 painter captured device Y {first_device_y}. A device Y of \
                 ~{double} (= VP_TOP − ROW_H) is the DOUBLE-translate bug \
                 (VirtualList self-translate at widget.rs:327 STACKED under the \
                 runtime translate at runtime.rs:10880). p6-5-01's \
                 parent_offset_windowing(true) drops the self-translate so the \
                 single runtime translate lands the row exactly here.",
                double = VP_TOP - ROW_H,
            );

            // (B) Band-aid-immune lower bound: the first visible row must NOT
            //     land a full row (or more) ABOVE the viewport top — the
            //     unambiguous double-translate signature (`−2·oy`).
            assert!(
                first_device_y > VP_TOP - ROW_H + 0.5,
                "DOUBLE-TRANSLATE GUARD: the first visible row's device Y \
                 ({first_device_y}) must be strictly above the \
                 double-translate landing (VP_TOP − ROW_H = {floor}). A row at \
                 or below that Y is the `−2·oy` double-translate this witness \
                 exists to catch (AP#18: restoring `− oy` at widget.rs:327 \
                 re-REDs this).",
                floor = VP_TOP - ROW_H,
            );
        });
    });
}
