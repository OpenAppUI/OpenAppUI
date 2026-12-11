//! BT-8 — `seam_widget_nested_paint_attributes_reads_to_inner_widget`
//! (P3.6 / SA78).
//!
//! **Producer:** A parent widget that has a child; the parent's
//! `paint()` body reads nothing; the child's `paint()` body reads
//! `signal_x`. `paint_subtree` recurses parent → child. Each level
//! pushes its own widget-tracking entry; the child's read should
//! attribute to the child (top of stack), NOT the parent.
//!
//! **Consumer:** [`openapp_signals::SignalRuntime::widget_subscription_count`]
//! for both parent and child.
//!
//! **Assertion:** post-paint, `widget_subscription_count(parent_id) == 0`
//! and `widget_subscription_count(child_id) == 1`. The single edge on
//! the child is `(child_id, signal_x_key, PaintOnly)`.
//!
//! **Mutation-resistance pin.** Change `current_widget_tracking()`
//! (in `openapp-signals`) from `last()` to `first()` (i.e., read the
//! bottom of the stack instead of the top); this test FAILS because
//! the child's read attributes to the parent (parent pushed first,
//! sits at the bottom).
//!
//! **Why this matters.** The natural maker error is "the parent is
//! painting, so reads inside its paint() tree attribute to the parent."
//! That is structurally wrong — every widget's `paint()` body owns its
//! own tracking scope, and recursive descent must re-attribute to each
//! child as it's entered. BT-8 pins this empirically.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// Parent widget that owns one child by `WidgetId` and reads NO
/// signals from its own paint() body. The `children` override surfaces
/// the child so `paint_subtree` recurses into it.
struct ParentSilentReader {
    child: std::cell::Cell<Option<WidgetId>>,
}

impl Renderable for ParentSilentReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Intentionally empty: the parent does NOT read any signals.
        // The only signal-driven edge in this test should come from
        // the child's paint body.
    }
}

impl Widget for ParentSilentReader {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(c) = self.child.get() {
            out.push(c);
        }
    }

    // P4.15.14-a — Class-1 fixture mirror (the `TestBox`/`deep_dirty`
    // precedent): the fixture gains the first-class intrinsic style
    // source so the connected solve sizes it to its declared 100×100 in
    // both worlds (a hook-less widget collapses to 0×0 under the
    // capture-fallback retirement, and a zero-bounds subtree never
    // paints — vacuously zeroing the child's paint-read subscription
    // this seam pins). `Renderable::layout`/`paint` are UNCHANGED.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
}

/// Child widget that reads `s` from its paint body. The PUSH inside
/// `paint_subtree` for the child should put `(child_id, PaintOnly)` on
/// top of the parent's entry; the read attributes to the TOP entry
/// (the child).
struct ChildPaintReader {
    s: Signal<i32>,
}

impl Renderable for ChildPaintReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.s.get();
    }
}

impl Widget for ChildPaintReader {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // P4.15.14-a — Class-1 fixture mirror (see `ParentSilentReader`
    // above): mirrors the `layout()` intrinsic (50×50); bodies UNCHANGED.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
}

#[test]
fn seam_widget_nested_paint_attributes_reads_to_inner_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            // Insert child FIRST so its WidgetId is known.
            let child = ChildPaintReader { s: s.clone() };
            let (child_id, _ch) = runtime.arena_mut().insert(Box::new(child));

            // Now insert the parent and wire the child id into it.
            let parent = ParentSilentReader {
                child: std::cell::Cell::new(Some(child_id)),
            };
            let (parent_id, _ph) = runtime.arena_mut().insert(Box::new(parent));
            runtime.set_root(parent_id);

            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);

            // Load-bearing assertion #1 — the parent did NOT subscribe
            // to anything (it read no signals from its paint body).
            assert_eq!(
                SignalRuntime::widget_subscription_count(parent_id),
                0,
                "P3.6 BT-8: the PARENT'S paint body reads no signals; \
                 it must have 0 subscriptions."
            );

            // Load-bearing assertion #2 — the child DID subscribe.
            assert_eq!(
                SignalRuntime::widget_subscription_count(child_id),
                1,
                "P3.6 BT-8: the CHILD'S paint body reads `s`; it must \
                 have exactly 1 subscription. \
                 Mutation-resistance: if `current_widget_tracking()` \
                 reads `first()` instead of `last()` (i.e., bottom of \
                 stack), the child's read attributes to the parent — \
                 this assertion FAILS (parent count = 1, child count \
                 = 0)."
            );

            // Load-bearing assertion #3 — the child's single edge is
            // `(s, PaintOnly)`.
            let tags = SignalRuntime::widget_signal_field_tags(child_id, &s);
            assert_eq!(
                tags,
                vec![FieldTag::PaintOnly],
                "P3.6 BT-8: child's edge MUST be tagged PaintOnly \
                 (the read was inside the child's paint() body)."
            );

            // Belt-and-braces: signal-side has the child exactly once.
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                1,
                "P3.6 BT-8: signal-side subscriber list contains the \
                 child exactly once, NOT the parent."
            );
        });
    });
}
