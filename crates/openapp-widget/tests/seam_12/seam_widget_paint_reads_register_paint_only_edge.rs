//! BT-1 — `seam_widget_paint_reads_register_paint_only_edge` (P3.6 / SA78).
//!
//! **Producer:** [`openapp_widget::Runtime::paint`] dispatching to the
//! crate-private `paint_subtree`, which calls
//! [`openapp_signals::SignalRuntime::push_widget_tracking`] with
//! `FieldTag::PaintOnly` before invoking the fixture widget's `paint()`
//! body containing `signal.get()`.
//!
//! **Consumer:** [`openapp_signals::SignalRuntime::widget_subscription_count`]
//! and the signal-side `signal_widget_subscriber_count` accessor.
//!
//! **Assertion:** allocate signal `s`; insert a fixture widget whose
//! `paint()` body calls `s.get()`; trigger `Runtime::paint(...)`; query
//! `widget_subscription_count(W)` and assert it equals 1.
//! `signal_widget_subscriber_count(s)` also equals 1.
//!
//! **Mutation-resistance pin (BT-1).** Revert the
//! `let _tracking_guard = SignalRuntime::push_widget_tracking(id,
//! FieldTag::PaintOnly);` line in `paint_subtree`; this test FAILS
//! because the read tracks to no widget and no edge registers.
//!
//! Per ARCH §12.3:4286–4326 the `(widget_id, signal_id, field_tag)`
//! edge shape is the load-bearing input to P3.7's propagation walk.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_test_worker::on_main;

// ── Fixture widget that reads `s` from its paint() body ───────────────

struct PaintReader {
    s: Signal<i32>,
}

impl Renderable for PaintReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The act of reading `s` here MUST register a
        // `(W, S, PaintOnly)` edge in the widget-side index, because
        // `paint_subtree` pushed a `(W, PaintOnly)` entry on the
        // widget-tracking stack before calling this body.
        let _ = self.s.get();
    }
}

impl Widget for PaintReader {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn seam_widget_paint_reads_register_paint_only_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let widget = PaintReader { s: s.clone() };
            let (id, _h) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(id);

            // Drive layout + paint. Phase 3.6: paint_subtree pushes
            // (id, PaintOnly) on the widget-tracking stack before
            // invoking PaintReader::paint, which reads s. The read
            // registers a (id, s.key, PaintOnly) edge.
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);

            // Load-bearing assertion #1 — widget-side subscription
            // count is exactly 1 (one edge: (id, s, PaintOnly)).
            assert_eq!(
                SignalRuntime::widget_subscription_count(id),
                1,
                "P3.6 BT-1: after paint, widget should have exactly \
                 ONE (signal, field_tag) edge. Mutation-resistance: if \
                 the `push_widget_tracking` call in paint_subtree is \
                 reverted, this assertion FAILS with count = 0."
            );

            // Load-bearing assertion #2 — the registered edge has the
            // EXPECTED FieldTag (PaintOnly because the read happens in
            // a paint() body, not a layout() body).
            let tags = SignalRuntime::widget_signal_field_tags(id, &s);
            assert_eq!(
                tags,
                vec![FieldTag::PaintOnly],
                "P3.6 BT-1: the (id, s) edge must be tagged PaintOnly. \
                 Mutation-resistance: if `paint_subtree` pushes \
                 `FieldTag::LayoutAffecting` by mistake, this assertion \
                 FAILS."
            );

            // Load-bearing assertion #3 — signal-side subscriber count
            // is exactly 1 (widget appears once on the signal-side
            // list regardless of edge count; for BT-1 there's only
            // one edge so the cardinality matches).
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                1,
                "P3.6 BT-1: signal-side widget_subscribers must show \
                 the widget exactly once."
            );

            // Stack must be empty post-paint (RAII guard popped) —
            // belt-and-braces, BT-4 is the dedicated test for this.
            assert!(
                SignalRuntime::current_widget_tracking().is_none(),
                "P3.6 BT-1: widget-tracking stack must be empty after \
                 paint returns (RAII guard pop discipline)."
            );
        });
    });
}
