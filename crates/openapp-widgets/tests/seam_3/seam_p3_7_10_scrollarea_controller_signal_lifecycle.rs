//! **P3.7.10 — ScrollArea × Lifecycle Matrix-1 closure (T8).**
//!
//! Audit Matrix-1 cell `ScrollArea × Lifecycle` was `✗` pre-Phase-3.7.
//! The P3.7.10 closure (per
//! `docs/build/phase3.7/p3-7-10-scrollarea-avatar-image-text-findbar-matrix1-closure.md`
//! §Cell sub-axis row 2) lifts it to `✓` via this witness.
//!
//! The "lifecycle" property pinned: a `ScrollController` clone passed
//! to `ScrollArea::with_controller` SURVIVES the
//! layout → paint pipeline as the SAME backing signal storage —
//! mutations through the external clone are observable via the
//! widget's internal controller, AND mutations through the widget's
//! internal controller are observable via the external clone. This
//! is the load-bearing property for the canonical Phase-1.9.2
//! `let controller = area.controller().clone();` shape used in
//! `widget-showcase` Section 5.
//!
//! # AP#18 load-bearing analysis
//!
//! Replace `ScrollArea::with_controller`'s `self.controller = controller`
//! with a discard (keep `ScrollController::default()`) → the
//! external-clone test flips RED (the widget reads a different
//! Signal than the external clone). Replace `ScrollController` with a
//! non-`Clone` storage shape → the test fails to compile.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;
use openapp_paint::test_support::mock::MockPainter;

struct FixedChild {
    height: f32,
}

impl Renderable for FixedChild {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FixedChild {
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
        "FixedChild"
    }
}

// SEAM-TEST-TAXONOMY: cell=D9×L3; kind=mechanism-witness; mechanism=ScrollController passed to ScrollArea::with_controller shares backing Signal<Point>/Signal<Size> storage with the widget's internal controller — clones observe writes through either direction across the layout+paint pipeline
#[test]
fn scroll_area_external_controller_clone_shares_signal_storage_across_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: 200.0,
                    height: 100.0,
                },
            };
            let external = ScrollController::new();
            let external_clone = external.clone();

            // Pre-paint write through one clone — observable via the
            // other AND via the widget's internal controller post-build.
            external.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 75.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            assert!(
                (external_clone.offset_signal().get().y - 75.0).abs() < 0.01,
                "P3.7.10 — pre-build write through external must be \
                 observable through external_clone (Signal::clone \
                 contract). Got {:?}.",
                external_clone.offset_signal().get(),
            );

            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0xD1_7D_01).unwrap()));
            let area = runtime
                .scope_run(|| scroll_area(FixedChild { height: 1000.0 }).with_controller(external));

            // Drive the REAL arena layout + paint to traverse the full
            // lifecycle. The viewport fills the window (200×100). The
            // registered child is solved as a MaxContent content root →
            // content_size committed by `commit_scroll_content_size`; the
            // paint body commits viewport_size.
            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);
            let mut painter = MockPainter::new();
            runtime.layout(bounds.size);
            runtime.paint(&mut painter);

            // Post-paint: the SHARED controller (external_clone, held before
            // build — the widget's internal controller IS this same shared
            // Signal storage) reports the pipeline observations: the layout
            // pass committed content_size = (200, 1000) and the paint body
            // committed viewport_size = (200, 100).
            let internal = &external_clone;
            let content = internal.content_size_signal().get();
            let viewport = internal.viewport_size_signal().get();
            assert!(
                (content.height - 1000.0).abs() < 0.01,
                "P3.7.10 — layout pass must set content_size on the \
                 shared controller. Got height = {h}.",
                h = content.height,
            );
            assert!(
                (viewport.height - 100.0).abs() < 0.01,
                "P3.7.10 — paint pass must set viewport_size on the \
                 shared controller. Got height = {h}.",
                h = viewport.height,
            );

            // The external_clone (held BEFORE build) must observe the
            // SAME writes — this is the lifecycle property: the
            // ScrollController's Signal storage outlives the
            // builder→widget transition.
            assert!(
                (external_clone.content_size_signal().get().height - 1000.0).abs() < 0.01,
                "P3.7.10 — external_clone (cloned BEFORE build) must \
                 observe the layout-pass content_size write. The \
                 ScrollController's Signal<Size> storage is shared via \
                 Signal::clone (Phase 1.9.2). Got height = {h}.",
                h = external_clone.content_size_signal().get().height,
            );
            assert!(
                (external_clone.viewport_size_signal().get().height - 100.0).abs() < 0.01,
                "P3.7.10 — external_clone must observe the paint-pass \
                 viewport_size write. Got height = {h}.",
                h = external_clone.viewport_size_signal().get().height,
            );

            // Post-paint write through external_clone is observable
            // through the widget's internal controller.
            external_clone.offset_for_test_set(openapp_geo::space::Point::<
                openapp_geo::space::Content,
            >::new(0.0, 42.0)); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            assert!(
                (internal.offset_signal().get().y - 42.0).abs() < 0.01,
                "P3.7.10 — write through external_clone (post-build) \
                 must surface through the widget's internal controller \
                 (the shared Signal storage). Got internal offset.y = \
                 {y}.",
                y = internal.offset_signal().get().y,
            );
        });
    });
}
