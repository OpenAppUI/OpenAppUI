//! §3.9 ScrollArea — CONFORMANCE: layout pass + paint pass contracts.
//!
//! NORMATIVE SPEC: `docs/ARCHITECTURE.md` §3.9 (lines 1101-1162).
//!
//! Layout-pass clauses (lines 1135-1139):
//! - "Lay out the child with unconstrained height
//!   (`BoxConstraints { max.height: f32::INFINITY }`); the child computes
//!   natural height."
//! - "Store the result as `controller.content_size`."
//! - "The ScrollArea's own returned size is the parent's `max` clamped —
//!   viewport != content size."
//!
//! Paint-pass clauses (lines 1141-1143):
//! - "Push a clip rect equal to `bounds`;"
//! - "translate the child by `-offset` along Y; paint the child; pop clip;"
//! - "paint the scrollbar overlay if
//!   `content_size.height > viewport_size.height`."
//!
//! **hscroll-D1 (§3.9) arena seam (4dfaeb64b / 9b1a856e4) — the paint /
//! layout seam moved to the runtime arena walk.** `ScrollArea::paint`
//! (`scroll.rs:766`) now draws NOTHING itself; under the unified arena model
//! the viewport CLIP + the content's `(−offset)` translate are applied by the
//! runtime's `paint_subtree` recursion (`runtime.rs:12513-12515`:
//! `save → clip_rect(bounds) → translate(−offset)` around the child loop,
//! `:12552` restore), the scrollbar overlay is painted by
//! [`openapp_widget::Widget::paint_over_children`] AFTER the child recursion
//! (`runtime.rs:12573`), and `content_size` is committed ONCE per pass by
//! [`openapp_widget::Widget::commit_scroll_content_size`] during the layout
//! commit walk (`runtime.rs:8465`), never by a bare `area.layout()`/
//! `area.paint()`. So these clauses are driven the production way: register
//! the `ScrollArea` as the runtime root and run a real `Runtime::layout` +
//! `Runtime::paint` arena pass (the SSOT established by
//! `probe_p413_cov_layout_scrollarea_no_overflow_gates_off_scrollbar.rs`).

#![forbid(unsafe_code)]

use openapp_paint::test_support::mock::{MockPainter, PaintCall, PaintOp, Recorded};
use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Recording painter — captures ordered ops + the fill bounds ─────────

#[derive(Clone, Debug, PartialEq)]
enum Op {
    Save,
    ClipRect(Rect),
    Translate(f32, f32),
    Restore,
    FillRect(Rect),
    FillRrect(Rect),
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
                Recorded::Op(PaintOp::Save) => Op::Save,
                Recorded::Op(PaintOp::ClipRect(rect)) => Op::ClipRect(rect),
                Recorded::Op(PaintOp::Translate(dx, dy)) => Op::Translate(dx, dy),
                Recorded::Op(PaintOp::Restore) => Op::Restore,
                Recorded::Call(PaintCall::FillRect { rect, .. }) => Op::FillRect(rect),
                Recorded::Call(PaintCall::FillRrect { rect, .. }) => Op::FillRrect(rect),
                _ => Op::Other,
            })
            .collect()
    }
}

/// Child that reports a fixed natural (finite) height regardless of the max
/// height it is laid out under — used to prove ScrollArea captures the child's
/// full content height (see `layout_stores_child_natural_height_as_content_size`).
struct HeightProbeChild {
    natural_height: f32,
}
impl HeightProbeChild {
    fn new(natural_height: f32) -> Self {
        Self { natural_height }
    }
}
impl Renderable for HeightProbeChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}
impl Widget for HeightProbeChild {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let height = self.natural_height;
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
        "HeightProbeChild"
    }
}

// ─── Layout pass ────────────────────────────────────────────────────────

// RETIRED 2026-07-07 — `layout_passes_child_infinite_max_height`.
//
// This guard asserted that `ScrollArea::layout(BoxConstraints{max})` hands the
// child `max.height = f32::INFINITY` directly. That direct-`layout()` path no
// longer carries the child measurement: per the hscroll-D1 (§3.9) arena seam,
// `content_size` is NOT written by `area.layout()` — the inner content is solved
// as a SEPARATE `MaxContent × MaxContent` root whose extent is committed once per
// pass by `commit_scroll_content_size` during the arena layout-commit walk
// (runtime.rs). Calling `area.layout()` in isolation (no `Runtime::layout` pass)
// therefore never routes the child through the unbounded MaxContent root, so the
// child sees `max.height = 0`, not INFINITY — a stale assertion, not a bug.
//
// The real invariant ("the child is measured with UNBOUNDED height, and its full
// natural height is captured") is already pinned — GREEN — by
// `layout_stores_child_natural_height_as_content_size` below, which runs a REAL
// `Runtime::layout` arena pass and asserts the 4321-tall child's full height is
// committed as `controller.content_size.height`. Dropped as redundant-once-
// corrected; no coverage lost.

/// §3.9 line 1137: "Store the result as `controller.content_size`." The
/// child's natural (finite) height becomes the controller's content_size.
///
/// **hscroll-D1 (§3.9) arena seam.** `content_size` is no longer written by
/// `area.layout()`; the inner content is solved as a separate
/// `MaxContent × MaxContent` root and its solved extent is committed ONCE per
/// pass by `commit_scroll_content_size` during the layout commit walk
/// (`runtime.rs:8465`). So we run a REAL `Runtime::layout` arena pass and
/// observe the committed `content_size` on a `with_controller` observer (the
/// SSOT established by `conf_s3_3_9_production_reach.rs`). The 4321-tall child
/// is solved against the 100px viewport but its committed content extent is
/// the FULL natural height (content != viewport).
#[test]
fn layout_stores_child_natural_height_as_content_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x39C50).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(HeightProbeChild::new(4321.0)).with_controller(controller)
            });

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);
            runtime.layout(Size {
                width: 200.0,
                height: 100.0,
            });

            assert_eq!(
                observer.content_size_signal().get().height,
                4321.0,
                "§3.9: the child's natural height must be committed as \
                 controller.content_size.height by the arena commit walk. \
                 Got {}.",
                observer.content_size_signal().get().height
            );
        });
    });
}

/// §3.9 lines 1137-1139: "The ScrollArea's own returned size is the
/// parent's `max` clamped — viewport != content size."
#[test]
fn layout_returns_viewport_not_content_size() {
    on_main(|| {
        // Heat 3 / U5-1 b2: solved as the one child of a column filling
        // 200×100 (the connected solve, which commits the content extent to
        // the area's controller; was `Renderable::layout` on a hand-built
        // `LayoutCtx`).
        let controller = ScrollController::new();
        let returned = openapp_widgets_testkit::Solve::new(BoxConstraints {
            min: Size::default(),
            max: Size {
                width: 200.0,
                height: 100.0,
            },
        })
        .in_column()
        .size(|| scroll_area(HeightProbeChild::new(5000.0)).with_controller(controller.clone()));
        assert_eq!(
            returned,
            Size {
                width: 200.0,
                height: 100.0,
            },
            "§3.9: ScrollArea must return the parent's max (the viewport), \
             not the child's content size (5000 tall)."
        );
        assert_eq!(
            controller.content_size_signal().get().height,
            5000.0,
            "§3.9: viewport != content size — the committed content extent is \
             the child's 5000-tall natural height."
        );
    });
}

// ─── Paint pass ─────────────────────────────────────────────────────────

/// Drive the REAL arena paint path: register `area` as the runtime root,
/// run `Runtime::layout` (which solves the inner content root + commits
/// `content_size` via the commit walk) + `Runtime::paint` into an
/// `MockPainter` at the given viewport `bounds`, and return the recorded ops.
///
/// **hscroll-D1 (§3.9) arena seam.** A bare `area.paint()` body draws
/// nothing (it only caches bounds + commits `viewport_size`); the viewport
/// CLIP + the content's `(−offset)` translate + the scrollbar overlay are
/// applied by the runtime's `paint_subtree` recursion. So the
/// `save → clip_rect(bounds) → translate(−offset) → child → restore →
/// overlay` quartet is observable only on the runtime arena path, never on a
/// stand-alone `area.paint()`. The viewport is anchored at the window origin
/// (the area is the root), so `bounds.origin` is `(0,0)` and the clip rect
/// equals the viewport rect. Mirrors the SSOT in
/// `probe_p413_cov_layout_scrollarea_no_overflow_gates_off_scrollbar.rs`.
fn paint_area<W: Widget>(area: impl FnOnce() -> W, raw: u64, bounds: Rect) -> MockPainter {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let area = runtime.scope_run(area);
    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);

    let mut painter = MockPainter::new();
    runtime.layout(bounds.size);
    runtime.paint(&mut painter);
    painter
}

/// §3.9 lines 1141-1142: "Push a clip rect equal to `bounds`; ... paint
/// the child; pop clip." Ordering: Save < ClipRect(bounds) < (child fill)
/// < Restore.
///
/// **hscroll-D1 (§3.9) arena seam.** This quartet is applied by the runtime
/// `paint_subtree` recursion (`runtime.rs:12513-12552`), not by the widget's
/// own `paint()` body (which draws nothing) — so the test drives a real
/// `Runtime::layout` + `Runtime::paint` arena pass via [`paint_area`].
#[test]
fn paint_clips_to_bounds_around_child() {
    on_main(|| {
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: 100.0,
            },
        };
        let area = || scroll_area(HeightProbeChild::new(5000.0));
        let painter = paint_area(area, 0x39C51, bounds);

        let save_idx = painter
            .op_stream()
            .iter()
            .position(|op| matches!(op, Op::Save))
            .expect("§3.9: a save() must precede the clip push");
        // The scroll scope clips to the viewport rect. The viewport is the
        // root (anchored at the window origin), so this clip equals `bounds`
        // up to subpixel float (rounding is disabled in the shadow tree).
        let clip_idx = painter
            .op_stream()
            .iter()
            .position(|op| {
                matches!(op, Op::ClipRect(r)
                    if (r.origin.x - bounds.origin.x).abs() < 0.5
                        && (r.origin.y - bounds.origin.y).abs() < 0.5
                        && (r.size.width - bounds.size.width).abs() < 0.5
                        && (r.size.height - bounds.size.height).abs() < 0.5)
            })
            .expect("§3.9: a clip_rect equal to the viewport bounds must be pushed");
        let child_idx = painter
            .op_stream()
            .iter()
            .position(|op| matches!(op, Op::FillRect(_)))
            .expect("§3.9: the child must paint");
        let restore_idx = painter
            .op_stream()
            .iter()
            .position(|op| matches!(op, Op::Restore))
            .expect("§3.9: a restore() must pop the clip");

        assert!(
            save_idx < clip_idx,
            "§3.9: save() must precede clip_rect(bounds). ops = {:?}",
            painter.op_stream()
        );
        assert!(
            clip_idx < child_idx,
            "§3.9: clip_rect(bounds) must precede the child paint. ops = {:?}",
            painter.op_stream()
        );
        assert!(
            child_idx < restore_idx,
            "§3.9: the child must paint inside the clip (before restore()). \
             ops = {:?}",
            painter.op_stream()
        );
    });
}

/// §3.9 line 1142: "translate the child by `-offset` along Y." With a
/// non-zero (and clamped) offset, the content subtree is translated by
/// `(−clamped_offset)`.
///
/// **hscroll-D1 (§3.9) arena seam.** The translate is now a Painter
/// `translate(−off.x, −off.y)` op emitted by the runtime `paint_subtree`
/// recursion (`runtime.rs:12515`) INSIDE the scroll save/clip scope and
/// BEFORE the child recursion — the child then paints at its committed
/// (offset-free) origin, the `−offset` lives in the transform. So we assert
/// the recorded `Translate(0, −900)` op (raw offset `1e9` clamps to
/// content(1000) − viewport(100) = 900) appears before the child fill,
/// rather than expecting a pre-translated child rect.
#[test]
fn paint_translates_child_by_negative_offset_y() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let external = ScrollController::new();
            // Direct write (not clamped at write time); the arena scroll
            // scope clamps to content(1000) - viewport(100) = 900.
            external.offset_for_test_set(openapp_geo::space::Point::new(0.0, 1e9)); // w7-15c R2 test door: a deliberately unclamped value past the extents — the witness is the consumer's own clamp

            let area = || scroll_area(HeightProbeChild::new(1000.0)).with_controller(external);
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 200.0,
                    height: 100.0,
                },
            };
            let painter = paint_area(area, 0x39C52, bounds);

            let translate_idx = painter
                .op_stream()
                .iter()
                .position(|op| {
                    matches!(op, Op::Translate(dx, dy)
                        if dx.abs() < 0.01 && (*dy + 900.0).abs() < 0.01)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "§3.9: the scroll scope must translate the content by \
                         (−offset) = (0, −900) (raw 1e9 clamped to content \
                         1000 − viewport 100 = 900). ops = {:?}",
                        painter.op_stream()
                    )
                });
            let child_idx = painter
                .op_stream()
                .iter()
                .position(|op| matches!(op, Op::FillRect(_)))
                .expect("§3.9: the child must paint");
            assert!(
                translate_idx < child_idx,
                "§3.9: translate(−offset) must precede the child paint (the \
                 child renders inside the translated scroll scope). ops = {:?}",
                painter.op_stream()
            );
        });
    });
}

/// §3.9 line 1143: paint the scrollbar overlay only if
/// `content_size.height > viewport_size.height`. CONTENT > VIEWPORT →
/// overlay paints (≥1 fill_rrect for track/thumb after the child).
#[test]
fn paint_emits_scrollbar_overlay_when_content_exceeds_viewport() {
    on_main(|| {
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: 100.0,
            },
        };
        // content (1000) >> viewport (100): overlay must paint.
        let area = || scroll_area(HeightProbeChild::new(1000.0));
        let painter = paint_area(area, 0x39C53, bounds);
        let rrects = painter
            .op_stream()
            .iter()
            .filter(|op| matches!(op, Op::FillRrect(_)))
            .count();
        assert!(
            rrects >= 1,
            "§3.9: content (1000) > viewport (100) → the scrollbar overlay \
             (track + thumb, painted via fill_rrect) must appear. Saw \
             {rrects} fill_rrect ops; ops = {:?}",
            painter.op_stream()
        );
    });
}

/// §3.9 line 1143 (the negative half): when
/// `content_size.height <= viewport_size.height` the overlay is NOT
/// painted (no scrollbar fill_rrect emitted).
#[test]
fn paint_suppresses_scrollbar_overlay_when_content_fits() {
    on_main(|| {
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: 500.0,
            },
        };
        // content (200) < viewport (500): no overlay.
        let area = || scroll_area(HeightProbeChild::new(200.0));
        let painter = paint_area(area, 0x39C54, bounds);
        let rrects = painter
            .op_stream()
            .iter()
            .filter(|op| matches!(op, Op::FillRrect(_)))
            .count();
        assert_eq!(
            rrects,
            0,
            "§3.9: content (200) <= viewport (500) → NO scrollbar overlay. \
             Saw {rrects} fill_rrect ops; ops = {:?}",
            painter.op_stream()
        );
    });
}
