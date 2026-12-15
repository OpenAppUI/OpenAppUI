//! BT-2 — `seam_widget_two_edges_paint_and_layout_distinct_field_tags`
//! (P3.6 / SA78; mechanism re-anchored by P4.15.14-a3 under the
//! explicit orchestrator ruling #12 grant — strength preserved).
//!
//! **Producer:** A fixture widget that reads the SAME signal from its
//! `paint()` body AND from its layout-feeding surface — the `layout()`
//! body (the bridged per-widget walk, deleted by P4.15.14-a) plus the
//! `taffy_style_contribution()` hook (the connected pass's hook-read surface, the
//! P4.15.14-a successor, executed by `ShadowTree::reconcile` under the
//! P4.15.14-a3 re-homed `LayoutAffecting` guard in `shadow.rs`).
//! **Consumer:** [`openapp_signals::SignalRuntime::widget_signal_field_tags`]
//! + the signal-side `signal_widget_subscriber_count`.
//!
//! **Assertion:** trigger `Runtime::layout(...)` then `Runtime::paint(...)`;
//! the widget should have TWO edges to the same signal — one
//! `LayoutAffecting` (from the layout-feeding read), one `PaintOnly`
//! (from paint; the paint walk's `PaintOnly` push survives 14-a). The
//! signal-side `widget_subscribers` list shows the widget exactly ONCE
//! (the widget side dedups on `WidgetId` alone; the FieldTag column
//! lives on the widget side only).
//!
//! **Mutation-resistance pins.** (1) Revert SD-4's full-tuple dedup
//! back to the pre-P3.6 `(widget, sig)`-only dedup (which would
//! silently drop the second registration since the widget is already
//! subscribed); this test FAILS because `widget_subscription_count`
//! reads 1 not 2. (2) TRANSFERRED per ruling #12: scratch-remove the
//! P4.15.14-a3 re-homed `push_widget_tracking(*id,
//! FieldTag::LayoutAffecting)` reconcile guard in `shadow.rs`; under
//! the applied 14-a deletion the layout-side edge never registers and
//! this test FAILS with 1 (PaintOnly only) instead of 2.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// Widget that reads the SAME signal from both `paint()` AND its
/// layout-feeding surface — the `layout()` body plus the
/// `taffy_style_contribution()` hook (the connected pass's channel, mirrored per
/// the orchestrator ruling #12 grant with the `layout()` body
/// UNCHANGED; the `WarmColdSignalLeaf` precedent). Each read happens
/// under a different FieldTag: PaintOnly per the paint walk's
/// push-discipline (which survives 14-a), LayoutAffecting per the
/// layout-side push-discipline (the bridged `layout_subtree` wrap
/// and/or its P4.15.14-a3 successor, the connected pass's `shadow.rs`
/// reconcile wrap — the SAME tuple, full-tuple-deduped). So the
/// bidirectional index should accumulate TWO distinct edges — never 1
/// (a dropped channel), never 3 (a non-idempotent double-register).
struct DualReader {
    s: Signal<i32>,
}

impl Renderable for DualReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Reading `s` here registers a (widget, s, PaintOnly) edge.
        let _ = self.s.get();
    }
}

impl Widget for DualReader {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // P4.15.14-a3 (ruling #12 grant) — the connected pass's layout-
    // feeding read surface: mirrors the `layout()` body's `s.get()`
    // read + its 50×50 size into the per-pass `taffy_style_contribution →
    // IntrinsicLeaf` hook. Registers the layout-side `LayoutAffecting`
    // edge under the re-homed reconcile guard (the same tuple the
    // bridged walk registers — deduped); the `paint()` body's
    // PaintOnly read is untouched.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let _ = self.s.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
}

#[test]
fn seam_widget_two_edges_paint_and_layout_distinct_field_tags() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let widget = DualReader { s: s.clone() };
            let (id, _h) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(id);

            // Drive layout FIRST (registers LayoutAffecting edge), then
            // paint (registers PaintOnly edge).
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);

            // Load-bearing assertion #1 — TWO distinct edges in the
            // widget-side index for the SAME (widget, signal) pair.
            assert_eq!(
                SignalRuntime::widget_subscription_count(id),
                2,
                "P3.6 BT-2: widget reads `s` from both its layout-feeding \
                 surface (`layout()` body + `taffy_style_contribution()` hook — one \
                 LayoutAffecting edge, full-tuple-deduped) and `paint()` \
                 (one PaintOnly edge) — must total 2 distinct edges. \
                 Mutation-resistance: reverting `Graph::subscribe_widget` \
                 dedup to `(widget, sig)`-only short-circuit makes the \
                 second registration a no-op → count = 1; scratch-removing \
                 the P4.15.14-a3 `shadow.rs` reconcile guard under the \
                 applied 14-a deletion drops the layout-side edge → count \
                 = 1 (PaintOnly only)."
            );

            // Load-bearing assertion #2 — both FieldTags present.
            let mut tags = SignalRuntime::widget_signal_field_tags(id, &s);
            tags.sort_by_key(|t| match t {
                FieldTag::LayoutAffecting => 0,
                FieldTag::PaintOnly => 1,
                // Exhaustiveness arm for the `FieldTag::AccessibilityOnly`
                // variant added in Phase 4.11 (a11y-republish routing). This
                // two-edge scenario produces only LayoutAffecting + PaintOnly,
                // so this arm is never hit at runtime; it exists solely so the
                // match is exhaustive. The load-bearing assertion below is
                // unchanged.
                FieldTag::AccessibilityOnly => 2,
                // Exhaustiveness arm for the `FieldTag::ContentScoped` variant
                // added in main-green D2 (narrow-damage geometry-preparation
                // tracking). This two-edge paint+layout scenario never produces
                // it; the arm exists solely so the match stays exhaustive. The
                // load-bearing assertion below is unchanged.
                FieldTag::ContentScoped => 3,
                // Exhaustiveness arm for `FieldTag::InteractionState` (card
                // `w3-05`: the runtime's read of a node's disabled input). This
                // paint+layout scenario never produces it; the arm keeps the
                // match exhaustive. The load-bearing assertion is unchanged.
                FieldTag::InteractionState => 4,
            });
            assert_eq!(
                tags,
                vec![FieldTag::LayoutAffecting, FieldTag::PaintOnly],
                "P3.6 BT-2: the two edges MUST have distinct FieldTags \
                 — one LayoutAffecting (from `layout()`), one PaintOnly \
                 (from `paint()`)."
            );

            // Load-bearing assertion #3 — the signal-side subscriber
            // list has the widget EXACTLY ONCE. The widget-side index
            // has the (widget, sig) pair under TWO tags; the signal-
            // side dedups on `widget` alone because the FieldTag
            // column lives only on the widget side (asymmetric column
            // shape per P3.6 Decision 2).
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                1,
                "P3.6 BT-2: signal-side widget_subscribers must list \
                 the widget exactly ONCE regardless of how many edges \
                 it has on this signal (asymmetric column shape — the \
                 FieldTag column lives only on the widget side)."
            );
        });
    });
}
