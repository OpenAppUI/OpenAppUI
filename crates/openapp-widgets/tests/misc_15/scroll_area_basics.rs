//! Integration tests for `ScrollArea` (P1.8.2). Verifier checklist
//! items #2 + #5 + #6 of `docs/build/phase1.8/p1-8-2-scroll-area.md`.
//!
//! Two tests:
//!
//! 1. `scroll_area_renders_only_visible_children` — paints a
//!    ScrollArea-wrapped tall child; asserts the viewport clip-rect was
//!    pushed before painting the child (so off-screen pixels never reach
//!    the framebuffer) and the child painted at its full content_size.
//! 2. `scroll_area_offset_clamps_to_content_height` — a programmatic
//!    `offset.set(1e9)` survives the next paint pass with the offset
//!    clamped to `content_height - viewport_height` (the paint pass is
//!    what runs the clamp; direct `offset.set` is not clamped per the
//!    controller's documented contract).
//!
//! # hscroll-D1 (§3.9) arena-path migration
//!
//! Pre-§3.9 the ScrollArea's OWN `paint()` body clipped + translated +
//! painted its (unregistered) inline child, so these tests drove a direct
//! `area.paint(...)` on an unregistered child. §3.9 retires that inline
//! fork: registered widgets are painted by the runtime's arena
//! `paint_subtree` recursion, which applies the viewport clip + the
//! `(−offset)` translate via the `Widget::scroll_offset` reader. These tests
//! now drive the REAL arena path (`Runtime::layout` + `Runtime::paint`) and
//! assert the `save → clip_rect(viewport) → translate(−offset)` scope wraps
//! the child fill — strictly stronger coverage.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;
use openapp_paint::test_support::mock::{MockPainter, PaintCall, PaintOp, Recorded};

// ─── Test child widget — paints a single fill_rect at its bounds ──────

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

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 100.0,
};

/// Register a ScrollArea(PaintedChild) as the runtime root, run a layout +
/// paint into the recording painter, return the op stream.
fn arena_ops(controller: ScrollController, child_h: f32, raw: u64) -> Vec<Recorded> {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let area = runtime
        .scope_run(|| scroll_area(PaintedChild { height: child_h }).with_controller(controller));
    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);
    let mut painter = MockPainter::new();
    runtime.layout(VIEWPORT);
    runtime.paint(&mut painter);
    painter.ordered()
}

// ─── Tests ─────────────────────────────────────────────────────────────

/// AC #5 (clip-then-translate): the arena paint path must push a clip rect
/// equal to the viewport `bounds` BEFORE recursing into the child's paint,
/// then pop the clip after. Off-screen content paints into nothing visible
/// because the clip cuts its pixels.
#[test]
fn scroll_area_renders_only_visible_children() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // 5000-pixel-tall child — 50× the viewport.
            let ops = arena_ops(ScrollController::new(), 5000.0, 0xD1_BA_01);

            let viewport_rect = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new (  0.0,  0.0 ),
                size: VIEWPORT,
            };

            // Locate Save -> ClipRect(viewport) -> ... -> child FillRect -> Restore.
            let save_idx = ops
                .iter()
                .position(|op| matches!(op, Recorded::Op(PaintOp::Save)))
                .expect("expected a save() before the scroll child paint");
            let clip_idx = ops
                .iter()
                .position(|op| matches!(op, Recorded::Op(PaintOp::ClipRect(r)) if *r == viewport_rect))
                .expect("expected a clip_rect(viewport) push on the arena path");
            let child_fill_idx = ops
                .iter()
                .position(
                    |op| matches!(op, Recorded::Call(PaintCall::FillRect { rect: r, .. }) if r.size.height >= 5000.0 - 0.5),
                )
                .expect("expected the child content fill_rect (height ~5000)");
            let restore_idx = ops
                .iter()
                .rposition(|op| matches!(op, Recorded::Op(PaintOp::Restore)))
                .expect("expected a restore() after the scroll child paint");

            assert!(
                save_idx < clip_idx,
                "save() must come before clip_rect(viewport): {ops:?}"
            );
            assert!(
                clip_idx < child_fill_idx,
                "clip_rect(viewport) must come before the child fill: {ops:?}"
            );
            assert!(
                child_fill_idx < restore_idx,
                "the child fill must come before restore(): {ops:?}"
            );

            // The child painted at its full content_size height (5000), not
            // the viewport height — the clip (not a re-layout) trims it.
            let child_fill = ops
                .iter()
                .find_map(|op| match op {
                    Recorded::Call(PaintCall::FillRect { rect: r, .. }) if r.size.height >= 5000.0 - 0.5 => Some(*r),
                    _ => None,
                })
                .expect("child fill_rect");
            assert!(
                (child_fill.size.height - 5000.0).abs() < 1.0,
                "child painted at content_size height (5000), not viewport: {child_fill:?}"
            );
        });
    });
}

/// Verifier checklist #5 + AC #5 paint-pass clamping. A direct
/// `controller.offset.set(0, 1e9)` is NOT clamped at write time (per the
/// controller's documented contract), but the arena paint path reads the
/// offset via `scroll_offset` and clamps it before translating the
/// content: max_offset = content − viewport = 1000 − 100 = 900, so the
/// content translate dy is −900.
#[test]
fn scroll_area_offset_clamps_to_content_height() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let external = ScrollController::new();
            // Direct write — bypass the clamping methods.
            external.offset_for_test_set(openapp_geo::space::Point::new(0.0, 1e9)); // w7-15c R2 test door: a deliberately unclamped value past the extents — the witness is the consumer's own clamp

            let ops = arena_ops(external, 1000.0, 0xD1_BA_02);

            // The content translate dy = −clamped_offset_y = −900.
            let mut last_translate_dy = 0.0;
            let mut found = false;
            for op in &ops {
                match op {
                    Recorded::Op(PaintOp::Translate(_dx, dy)) => last_translate_dy = *dy,
                    Recorded::Call(PaintCall::FillRect { rect: r, .. })
                        if r.size.height >= 1000.0 - 0.5 =>
                    {
                        found = true;
                        break;
                    }
                    _ => {}
                }
            }
            assert!(
                found,
                "expected the child content fill (height ~1000): {ops:?}"
            );
            assert!(
                (last_translate_dy - (-900.0)).abs() < 1.0,
                "the content translate dy before the child fill must equal \
                 −clamped_offset_y (=−900); got {last_translate_dy} (ops: {ops:?})"
            );
        });
    });
}
