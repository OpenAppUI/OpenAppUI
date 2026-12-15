//! P4.4 PLAN §8.5 #46 — AccessKit publishes AFTER present (trace ordering).
//!
//! # What this pins
//!
//! Per PLAN §8.5 #46 + ARCH §12.7 (frame lifecycle steps 9 then 10),
//! the `accesskit::publish` trace event MUST fire AFTER the `widget::paint`
//! span in the per-frame trace stream. AT clients observe a fully-
//! rendered frame BEFORE the new tree-update arrives.
//!
//! The test installs a [`TestSubscriber`] (`openapp-trace`'s test seam),
//! constructs a no-op widget runtime, ticks one frame, and asserts the
//! recorded trace stream's `widget::paint` span exit happens BEFORE
//! the `accesskit::publish` event.
//!
//! # Why this lives in `openapp-widget/tests/`
//!
//! The runtime's `tick` calls both `paint(...)` (which emits the
//! `widget::paint` span via `openapp-trace`'s `span_enter!` macro) and
//! `publish_ax()` (which emits the `accesskit::publish` event). The
//! ordering contract is owned by the runtime crate; the test lives
//! here so it can construct a runtime directly without depending on
//! the umbrella's higher layers.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_trace::TestSubscriber;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use std::num::NonZeroU64;

/// Minimal widget for the ordering test — no-op paint + no-op layout
/// plus no children. Just enough to drive the runtime's paint pass so
/// the `widget::paint` trace span fires (the pass returns early when no
/// root is set per `runtime.rs:2984`).
struct NoOpWidget;

impl Renderable for NoOpWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for NoOpWidget {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "NoOpWidget"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

// SEAM-TEST-TAXONOMY: cell=D3 × L8; kind=ship-gate; mechanism=Runtime::tick emits accesskit::publish trace event AFTER widget::paint span in the recorded trace stream — pins frame-lifecycle step-10-after-step-8/9 ordering per PLAN §8.5 #46 + ARCH §12.7
#[test]
fn ax_publish_event_fires_after_widget_paint_span() {
    let installed = TestSubscriber::install();
    let window_id = WindowId::from_raw(NonZeroU64::new(1).expect("non-zero"));

    let mut runtime = Runtime::new(window_id);
    // Insert a root widget so the runtime's paint pass actually fires
    // the `widget::paint` span (paint returns early with no root).
    let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(NoOpWidget));
    runtime.set_root(root_id);
    let mut painter = MockPainter::new();
    // One tick with no events; the frame loop still runs all steps.
    runtime.tick(
        &[],
        Size {
            width: 100.0,
            height: 100.0,
        },
        &mut painter,
    );

    let records = installed.subscriber().records();
    // Find the indices of `widget::paint` span entries / exits and the
    // `accesskit::publish` event. The trace stream is a flat ordered
    // list per the canonical TestSubscriber shape.
    let mut paint_seen_at: Option<usize> = None;
    let mut publish_at: Option<usize> = None;
    for (idx, rec) in records.iter().enumerate() {
        if rec.name == "widget::paint" {
            paint_seen_at = Some(idx);
        }
        if rec.name == "accesskit::publish" {
            publish_at = Some(idx);
        }
    }
    let paint_idx = paint_seen_at.expect(
        "widget::paint span/event must be emitted by Runtime::tick — \
         step 8 of the frame lifecycle (P4.4 trace-ordering pin)",
    );
    let publish_idx = publish_at.expect(
        "accesskit::publish event must be emitted by Runtime::tick — \
         step 10 of the frame lifecycle (P4.4 + PLAN §8.5 #46)",
    );
    assert!(
        paint_idx < publish_idx,
        "widget::paint (idx {}) must fire BEFORE accesskit::publish (idx {}) \
         — PLAN §8.5 #46 + ARCH §12.7 step-10-after-step-9 ordering",
        paint_idx,
        publish_idx
    );
}
