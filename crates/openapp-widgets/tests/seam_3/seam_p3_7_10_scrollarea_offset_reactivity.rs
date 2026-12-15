//! **P3.7.10 — ScrollArea × Reactivity Matrix-1 closure (T6).**
//!
//! Audit Matrix-1 cell `ScrollArea × Reactivity` was `✗` pre-Phase-3.7.
//! The P3.7.10 closure (per
//! `docs/build/phase3.7/p3-7-10-scrollarea-avatar-image-text-findbar-matrix1-closure.md`
//! §Cell sub-axis row 2) lifts it to `✓` via this witness.
//!
//! Pins the load-bearing chain:
//!
//!   ScrollController.offset.set(...)
//!     → next paint reads offset.get() via the `scroll_offset` reader
//!     → the runtime's arena `paint_subtree` translates the content by
//!       `(−offset)` before descending into the child
//!
//! The chain is what makes the ScrollArea reactive to programmatic
//! scroll-position writes (the consumer scenario where a button click
//! sets `controller.scroll_to(Point { y: 500 })`).
//!
//! # hscroll-D1 (§3.9) arena-path migration
//!
//! Pre-§3.9 the ScrollArea's OWN `paint()` body clipped + translated +
//! painted its (unregistered) inline child, so this witness drove a direct
//! `area.paint(...)` on an unregistered child and read the child fill-rect
//! origin (`bounds.y − offset_y`). §3.9 retires that inline fork: registered
//! widgets are painted by the runtime's arena `paint_subtree` recursion,
//! which applies the viewport clip + the `(−offset)` translate via the
//! `Widget::scroll_offset` reader; the content's COMMITTED bounds stay
//! offset-free at the viewport top-left and the offset surfaces as a painter
//! `translate`. This witness therefore now drives the REAL arena path
//! (`Runtime::layout` + `Runtime::paint`) — strictly stronger coverage — and
//! asserts the offset surfaces as a `translate(0, −offset_y)` painter op
//! emitted immediately before the child's fill (inside the scroll clip
//! scope).
//!
//! # AP#18 load-bearing analysis
//!
//! Revert `Widget::scroll_offset` (ScrollArea's override) to `None`, or
//! revert `paint_subtree`'s `translate(-off.x, -off.y)` → the content paints
//! un-translated for both pre + post writes → the post-write assertion (a
//! `translate(0, −250)` before the child fill) flips RED.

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

/// Child widget that records its paint-bounds via a single fill_rect call at
/// the bounds the runtime hands it (the committed, offset-free content rect).
struct PaintReportingChild {
    height: f32,
}

impl Renderable for PaintReportingChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}

impl Widget for PaintReportingChild {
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
        "PaintReportingChild"
    }
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 100.0,
};

/// Drive the REAL arena path: register the ScrollArea as the runtime root,
/// run a layout + paint into the recording painter, return the op stream.
fn arena_layout_then_paint(controller: ScrollController, raw: u64) -> Vec<Recorded> {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let area = runtime.scope_run(|| {
        scroll_area(PaintReportingChild { height: 1000.0 }).with_controller(controller)
    });
    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);
    let mut painter = MockPainter::new();
    runtime.layout(VIEWPORT);
    runtime.paint(&mut painter);
    painter.ordered()
}

/// The translate `dy` (if any) emitted immediately before the child's
/// fill_rect. Returns the `dy` of the LAST `Translate` op that precedes the
/// FIRST `FillRect` whose height matches the content (the child body).
fn translate_dy_before_child_fill(ops: &[Recorded]) -> f32 {
    let mut last_translate_dy = 0.0;
    for op in ops {
        match op {
            Recorded::Op(PaintOp::Translate(_dx, dy)) => last_translate_dy = *dy,
            Recorded::Call(PaintCall::FillRect { rect: r, .. })
                if r.size.height >= 1000.0 - 0.5 =>
            {
                return last_translate_dy;
            }
            _ => {}
        }
    }
    panic!("expected the child fill_rect (content-height ~1000) in the op stream: {ops:?}");
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ScrollController::offset_signal.set() write surfaces through the arena paint_subtree via the scroll_offset reader, translating the content subtree by -offset before the child paints on the next paint pass
#[test]
fn scroll_area_offset_signal_write_translates_child_paint_origin() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Pre-write: offset (0,0) → no translate before the child fill.
            let pre_ctrl = ScrollController::new();
            let pre_ops = arena_layout_then_paint(pre_ctrl.clone(), 0xD1_7A_01);
            let pre_dy = translate_dy_before_child_fill(&pre_ops);
            assert!(
                pre_dy.abs() < 0.01,
                "P3.7.10 — pre-write content translate dy must be 0 (offset 0). \
                 Got {pre_dy}.",
            );

            // Write the offset signal. A direct .set is NOT clamped (per its
            // rustdoc) but the `scroll_offset` clamp pins it to
            // `[0, content − viewport] = [0, 900]` at paint time.
            let post_ctrl = ScrollController::new();
            post_ctrl.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 250.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            let post_ops = arena_layout_then_paint(post_ctrl, 0xD1_7A_02);
            let post_dy = translate_dy_before_child_fill(&post_ops);
            assert!(
                (post_dy - (-250.0)).abs() < 0.01,
                "P3.7.10 — post-write content translate dy must equal −offset_y \
                 (=−250) so the new offset surfaces through the arena paint \
                 path. Got dy = {post_dy}. The reactivity chain is: \
                 ScrollController.offset.set → paint_subtree reads via \
                 scroll_offset → painter.translate(0, −offset_y) before the \
                 child fill.",
            );
        });
    });
}
