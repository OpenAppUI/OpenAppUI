//! §3.9 ScrollArea — CONFORMANCE: single-child constraint +
//! v0.1 vertical-only.
//!
//! NORMATIVE SPEC: `docs/ARCHITECTURE.md` §3.9 (lines 1101-1162).
//!
//! Clauses pinned here:
//!
//! - "Single-child only per the lego-catalog doctrine ... Users wrapping
//!   multiple children pass a `column(...)` or `row(...)` inside."
//!   (lines 1125-1127). Pinned via `column(...)` as the child.
//! - "v0.1 vertical scroll only. Horizontal scroll is deferred to v0.2 ...
//!   the v0.1 ScrollArea ignores `offset.x`." (lines 1129-1133). The
//!   `ScrollController` carries 2D offset state but the ScrollArea must
//!   never act on `offset.x`.
//!
//! Code: `crates/openapp-widgets/src/scroll.rs:275` (`child: Option<C>` —
//! exactly one), `:1572-1582` (`scroll_offset` forces `x = 0` when
//! `!horizontal_enabled`), `:735` (Scroll arm ignores `delta_x`).
//!
//! **hscroll-D1 (§3.9) arena seam (4dfaeb64b / 9b1a856e4).** `content_size` is
//! no longer written by `area.layout()`; the inner content is solved as a
//! separate `MaxContent × MaxContent` root and committed ONCE per pass by
//! `commit_scroll_content_size` during the layout commit walk
//! (`runtime.rs:8465`). And `ScrollArea::paint` draws nothing — the content's
//! `(−offset)` translate is applied by the runtime `paint_subtree` recursion
//! (`runtime.rs:12515`), which (via `scroll_offset`) forces the X component to
//! 0 for a vertical-only (horizontal-disabled) viewport. So the content_size +
//! offset-x clauses are driven the production way: register the `ScrollArea`
//! as the runtime root and run a real `Runtime::layout` / `Runtime::paint`
//! arena pass (the SSOT in `conf_s3_3_9_production_reach.rs` +
//! `probe_p413_cov_layout_scrollarea_no_overflow_gates_off_scrollbar.rs`).

#![forbid(unsafe_code)]

use openapp_paint::test_support::mock::{MockPainter, PaintCall, PaintOp, Recorded};
use std::num::NonZeroU64;

use openapp_geo::{Point, Rect, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{column, scroll_area, text, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Recording painter — captures fill_rect bounds (for the child
// translation check) ────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Op {
    FillRect(openapp_geo::space::Rect<openapp_geo::space::Committed>),
    Translate(f32, f32),
    Other,
}

/// This file's op view of MockPainter's ordered stream (U5-13); every
/// other call reads as `Op::Other`.
trait OpStream {
    fn op_stream(&self) -> Vec<Op>;
}
impl OpStream for MockPainter {
    fn op_stream(&self) -> Vec<Op> {
        self.ordered()
            .into_iter()
            .map(|step| match step {
                Recorded::Call(PaintCall::FillRect { rect, .. }) => Op::FillRect(rect),
                Recorded::Op(PaintOp::Translate(dx, dy)) => Op::Translate(dx, dy),
                _ => Op::Other,
            })
            .collect()
    }
}

/// Test child painting a single fill_rect at its bounds (so the
/// translated origin is observable).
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
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let height = self.height;
        Some(Box::new(move |input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PaintedChild"
    }
}

fn first_child_fill(
    painter: &MockPainter,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    painter
        .op_stream()
        .iter()
        .filter_map(|op| match op {
            Op::FillRect(r) => Some(*r),
            _ => None,
        })
        .next()
        .expect("expected a child fill_rect")
}

/// §3.9 lines 1125-1127: "Single-child only ... Users wrapping multiple
/// children pass a `column(...)` or `row(...)` inside." Pinned by the
/// canonical doc shape: a `column(...)` of many items IS the single
/// child. The whole stack lays out + reports a content extent taller than
/// the viewport (the multi-child wrap works exactly as the doc prescribes).
///
/// **hscroll-D1 (§3.9) arena seam.** `content_size` is committed by the arena
/// commit walk, not by `area.layout()`; so we register the area as the runtime
/// root, run a real `Runtime::layout`, and observe the committed
/// `content_size` on a `with_controller` observer (the SSOT in
/// `conf_s3_3_9_production_reach.rs`).
#[test]
fn single_child_hosts_a_column_of_many_children() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The doc's prescribed multi-child idiom: wrap in column().
            let controller = ScrollController::new();
            let observer = controller.clone();
            let area = openapp_widget::build_arena::paint_build(|| {
                scroll_area(column().children((0..50).map(|i| text(format!("Item {i}")))))
                    .with_controller(controller)
            });

            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x53_C0_01).unwrap()));
            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);
            runtime.layout(Size {
                width: 300.0,
                height: 120.0,
            });

            // The wrapped column of 50 items measures taller than the 120px
            // viewport — single-child wrap of multiple children works. The
            // committed content extent (the solved column height) must exceed
            // the viewport.
            assert!(
                observer.content_size_signal().get().height > 120.0,
                "§3.9: the single child (a column of 50 items) must report a \
                 content extent taller than the viewport. Got {}",
                observer.content_size_signal().get().height
            );
        });
    });
}

/// §3.9 lines 1129-1133: "the v0.1 ScrollArea ignores `offset.x`." Even
/// when the controller carries a non-zero `offset.x` (a future-v0.2
/// horizontal producer), the content must NOT be translated horizontally.
///
/// **hscroll-D1 (§3.9) arena seam.** The content's `(−offset)` translate is
/// applied by the runtime `paint_subtree` recursion (`runtime.rs:12515`:
/// `translate(−off.x, −off.y)`), and `ScrollArea::scroll_offset`
/// (`scroll.rs:1578-1580`) FORCES `off.x = 0` for a vertical-only
/// (horizontal-disabled, the default) viewport regardless of what wrote
/// `offset.x`. So we drive a real `Runtime::layout` + `Runtime::paint` arena
/// pass and assert that EVERY recorded `translate` carries a ZERO horizontal
/// component (offset.x = 250 is dropped) and the child paints at the viewport
/// x-origin — never shifted left by offset.x.
#[test]
fn paint_ignores_controller_offset_x() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let external = ScrollController::new();
            // A future-v0.2 horizontal producer wrote a non-zero x offset.
            external.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(250.0, 0.0),
            );

            let area = openapp_widget::build_arena::paint_build(|| {
                scroll_area(PaintedChild { height: 1000.0 }).with_controller(external)
            });

            let bounds = Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: 200.0,
                    height: 100.0,
                },
            };

            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x53_C0_02).unwrap()));
            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            let mut painter = MockPainter::new();
            runtime.layout(bounds.size);
            runtime.paint(&mut painter);

            // The scroll scope MUST have translated the content (a non-empty,
            // overflowing area). Every recorded translate must carry a ZERO
            // horizontal component — offset.x (=250) is ignored on the
            // vertical-only path.
            let translates: Vec<(f32, f32)> = painter
                .op_stream()
                .iter()
                .filter_map(|op| match op {
                    Op::Translate(dx, dy) => Some((*dx, *dy)),
                    _ => None,
                })
                .collect();
            assert!(
                !translates.is_empty(),
                "§3.9: the arena scroll scope must translate the content. \
                 ops = {:?}",
                painter.op_stream()
            );
            for (dx, _dy) in &translates {
                assert_eq!(
                    *dx, 0.0,
                    "§3.9 v0.1 vertical-only: ScrollArea must IGNORE controller \
                     offset.x — the content's horizontal translate must be 0 \
                     (never shifted by offset.x = 250). Got translate dx = {}.",
                    dx
                );
            }

            // And the child paints at the viewport x-origin (offset-free).
            let child = first_child_fill(&painter);
            assert_eq!(
                child.origin.x, bounds.origin.x,
                "§3.9 v0.1 vertical-only: the painted child x-origin must equal \
                 the viewport x-origin ({}), never be shifted by offset.x. \
                 Got {}.",
                bounds.origin.x, child.origin.x
            );
        });
    });
}

/// §3.9 lines 1129-1133 (input side): a mouse wheel with a non-zero
/// `delta_x` must NOT move `offset.x`. The vertical-only contract holds
/// for input, not just paint.
///
/// `last_bounds` is private; we seed it the production way — by running a
/// `paint()` pass first (paint caches its `bounds` into `last_bounds`,
/// `scroll.rs:499`), then dispatching the wheel event.
#[test]
fn scroll_wheel_ignores_delta_x() {
    on_main(|| {
        // w5-14a: the wheel is the runtime's declared-viewport step — a
        // vertical-only area declares `ScrollAxes::Vertical`, so the mounted
        // area gets a dispatched wheel and its x must not move.
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let sink = std::rc::Rc::clone(&slot);
        let mut h = openapp_widgets_testkit::mount_at(
            Size {
                width: 400.0,
                height: 300.0,
            },
            Size {
                width: 200.0,
                height: 100.0,
            },
            move || {
                let area = scroll_area(PaintedChild { height: 1000.0 });
                *sink.borrow_mut() = Some(area.controller().clone());
                area
            },
        );
        let controller = slot.borrow_mut().take().expect("the area was built");
        let _ = openapp_widgets_testkit::wheel(&mut h, Point::new(50.0, 50.0), 300.0, 0.0);

        assert_eq!(
            controller.offset_signal().get().x,
            0.0,
            "§3.9 v0.1 vertical-only: a wheel delta_x=300 must NOT move \
             offset.x. Got {}.",
            controller.offset_signal().get().x
        );
    });
}
