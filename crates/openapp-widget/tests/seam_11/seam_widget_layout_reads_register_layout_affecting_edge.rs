//! BT-6 — `seam_widget_layout_reads_register_layout_affecting_edge`
//! (P3.6 / SA78; mechanism re-anchored by P4.15.14-a3 under the
//! explicit orchestrator ruling #12 grant — strength preserved).
//!
//! Mirror of BT-1 but for the **layout-feeding read surface**. The
//! fixture widget reads `signal.get()` from its layout-feeding
//! surface — its `layout()` body (the bridged world's per-widget walk,
//! where the old `layout_subtree` pushed `(id, FieldTag::LayoutAffecting)`
//! before invoking the body) AND its `taffy_style_contribution()` hook (the
//! connected pass's per-pass hook-read surface, the P4.15.14-a
//! successor of the layout-body read, which `ShadowTree::reconcile`
//! executes under the P4.15.14-a3 re-homed `(id,
//! FieldTag::LayoutAffecting)` guard in `shadow.rs`). Either channel
//! registers the SAME `(id, signal_key, LayoutAffecting)` edge — the
//! subscription index dedups on the full tuple (P3.6 SD-4) — so the
//! LAW this fence pins (a widget's layout-feeding signal read
//! registers a `LayoutAffecting` edge) holds on the double-registered
//! bridged world AND under the applied 14-a deletion, with count
//! exactly 1.
//!
//! **Producer:** [`openapp_widget::Runtime::layout`] — bridged world:
//! `layout_subtree`'s per-widget wrap around `widget.layout(...)`
//! (deleted by P4.15.14-a); connected world (the successor):
//! `ShadowTree::reconcile`'s per-widget
//! `push_widget_tracking(*id, FieldTag::LayoutAffecting)` wrap around
//! the `taffy_style_contribution` / `measure_context` hook reads
//! (`shadow.rs`, P4.15.14-a3).
//! **Consumer:** [`openapp_signals::SignalRuntime::widget_signal_field_tags`].
//!
//! **Assertion:** allocate signal `s`; insert a fixture widget whose
//! layout-feeding surface (`layout()` body + `taffy_style_contribution()` hook)
//! calls `s.get()`; trigger `Runtime::layout(viewport)`;
//! the widget should have exactly one edge `(s, LayoutAffecting)`.
//!
//! **Mutation-resistance pin (TRANSFERRED per ruling #12).**
//! Scratch-remove the P4.15.14-a3 re-homed
//! `let _tracking_guard = openapp_signals::SignalRuntime::push_widget_tracking(
//! *id, openapp_signals::FieldTag::LayoutAffecting);` reconcile-loop
//! guard in `shadow.rs`; under the applied 14-a deletion (where
//! `layout_subtree` no longer exists) this test FAILS because no edge
//! registers (count = 0).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// Fixture widget that reads `s` from its layout-feeding surface: the
/// `layout()` body (the bridged per-widget walk's channel) AND the
/// `taffy_style_contribution()` hook (the connected pass's hook-read surface —
/// the P4.15.14-a successor of the layout-body read, mirrored per the
/// orchestrator ruling #12 grant with the `layout()` body UNCHANGED;
/// the `WarmColdSignalLeaf` precedent). Both reads register the SAME
/// `(id, s, LayoutAffecting)` edge (full-tuple dedup, P3.6 SD-4), so
/// the count stays exactly 1 on the double-registered bridged world
/// AND under the applied deletion.
struct LayoutReader {
    s: Signal<i32>,
}

impl Renderable for LayoutReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Empty paint — keep the layout-vs-paint signal-attribution
        // cleanly separated for the BT-6 assertion.
    }
}

impl Widget for LayoutReader {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // P4.15.14-a3 (ruling #12 grant) — the connected pass's layout-
    // feeding read surface: mirrors the `layout()` body's `s.get()`
    // read + its 50×50 size into the per-pass `taffy_style_contribution →
    // IntrinsicLeaf` hook. `ShadowTree::reconcile` executes this read
    // EVERY pass under the re-homed `LayoutAffecting` guard, so the
    // edge registers without the deleted `layout_subtree` walk.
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
fn seam_widget_layout_reads_register_layout_affecting_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let widget = LayoutReader { s: s.clone() };
            let (id, _h) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(id);

            // Drive layout only — paint not required.
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Load-bearing assertion #1 — exactly one edge.
            assert_eq!(
                SignalRuntime::widget_subscription_count(id),
                1,
                "P3.6 BT-6: after layout, widget should have ONE edge \
                 (from the layout-feeding read — the `layout()` body on \
                 the bridged walk and/or the `taffy_style_contribution()` hook on \
                 the connected pass; the SAME (id, s, LayoutAffecting) \
                 tuple, full-tuple-deduped). Mutation-resistance \
                 (P4.15.14-a3, transferred per ruling #12): scratch- \
                 remove the re-homed `push_widget_tracking` reconcile \
                 guard in `shadow.rs` and this assertion FAILS with \
                 count = 0 under the applied 14-a deletion."
            );

            // Load-bearing assertion #2 — the edge is LayoutAffecting.
            let tags = SignalRuntime::widget_signal_field_tags(id, &s);
            assert_eq!(
                tags,
                vec![FieldTag::LayoutAffecting],
                "P3.6 BT-6: the (id, s) edge MUST be tagged \
                 LayoutAffecting (reads happened on the layout-feeding \
                 surface, not in `paint()`). Mutation-resistance: if the \
                 layout-side tracking guard (the bridged `layout_subtree` \
                 wrap, or its P4.15.14-a successor — the connected \
                 pass's `shadow.rs` reconcile wrap) pushes \
                 `FieldTag::PaintOnly` by mistake, this FAILS."
            );

            // Belt-and-braces: stack empty post-layout.
            assert!(
                SignalRuntime::current_widget_tracking().is_none(),
                "P3.6 BT-6: widget-tracking stack must be empty after \
                 layout returns."
            );
        });
    });
}
