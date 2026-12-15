//! P1.9.2 SA32 integration test — `column().child(container().child(
//! scroll_area(list)))` post-warmup wheel events advance the
//! controller's offset.
//!
//! **Producer:** synthetic [`openapp_platform::UiEvent::Scroll`]
//! events injected via [`openapp_platform::run_synthetic::run_synthetic`].
//! **Consumer:** [`openapp::ScrollController::offset_signal`] read after the
//! synthetic run completes.
//!
//! The test wraps `ScrollArea` inside `Container` (the offending
//! parent in the SA32 silent-skip bug). With the P1.9.2 fix in place,
//! `Container::__lay_out_children` pre-measures its child via
//! `child.layout(ctx, ...)` + `ctx.record_pre_measure(child_id)` so
//! `ScrollArea::Renderable::layout` runs and writes
//! `controller.content_size`. Without the fix, `content_size` stays
//! `Size::default()`, the offset clamp returns 0, and `offset.y` does
//! NOT advance under wheel input — exactly the regression target.
//!
//! The test_body is reachable through the umbrella `openapp::*` exactly
//! as the production examples are, mirroring the
//! `tests/phase1_8_demo_apps_ship_gate.rs` precedent.

#![allow(clippy::cast_precision_loss)]

use openapp::{
    column, container, scroll_area, text, Point, SignalScope, Size, UiEvent, WidgetApp,
    WindowConfig,
};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::run_synthetic::run_synthetic;

const WINDOW_SIZE: Size = Size {
    width: 1024.0,
    height: 768.0,
};

// ── Singleton worker (mirrors `phase1_8_demo_apps_ship_gate.rs`) ────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_test_worker::on_main(move || openapp_widget::build_arena::paint_build(f))
}

/// P1.9.2 SA32 regression target — `Container` parent must
/// pre-measure `ScrollArea` so `controller.content_size` is written
/// and wheel events advance the offset.
#[test]
fn p1_9_2_scroll_inside_container_advances_offset() {
    on_main(|| {
        with_mock_backend(|| {
            let _scope = SignalScope::new();
            let list = openapp_widget::build_arena::paint_build(|| {
                let mut list = column().gap(2.0);
                for i in 1..=100_i32 {
                    list = list.child(text(format!("Item {i}")));
                }
                list
            });
            // P1.9.2 — bind the controller via the `ScrollArea::controller()`
            // accessor (staff amendment 2). We clone the controller out so we
            // retain a reference to the widget-owned controller.
            let area = openapp_widget::build_arena::paint_build(|| scroll_area(list));
            let controller = area.controller().clone();
            // Container is the offending parent in the SA32 silent-
            // skip bug. `column().child(area)` alone would not
            // reproduce because Column's pre-measure path via
            // `compute_child_layouts_from_arena` honors the contract;
            // the bug surfaces only when an `__lay_out_children`
            // override returns a rect for a child it didn't
            // pre-measure.
            let body = || WidgetApp::root(column().child(container().body(area)));
            let app = WidgetApp::new_once(body);

            let cfg = WindowConfig::default().size(WINDOW_SIZE);
            // Per `scroll.rs:596-600` ("Positive delta_y = 'content
            // scrolls down'; offset goes up by delta_y"), use +200
            // to drive a downward scroll past the offset=0 floor.
            let mut events = Vec::new();
            for _ in 0..5 {
                events.push(UiEvent::Scroll {
                    pos: Point::new(100.0, 100.0),
                    delta_x: 0.0,
                    delta_y: 200.0,
                    modifiers: Default::default(),
                    phase: openapp_platform::ScrollPhase::Moved,
                });
            }
            // 1 warmup frame, then 5 wheel events (6 frames total).
            let report = run_synthetic(app, cfg, events, 6).expect("synthetic run ok");
            assert_eq!(report.paints, 6, "6 frames painted including post-scroll");
            assert_eq!(report.events_dispatched, 5, "5 scroll events dispatched");
            // The load-bearing P1.9.2 SA32 assertion. Without the
            // Container pre-measure fix, this fails with `offset.y =
            // 0` (the silent-skip bug).
            assert!(
                controller.offset_signal().get().y > 0.0,
                "P1.9.2 SA32 regression target: ScrollArea inside Container \
                 must respond to wheel events. offset.y was {} (expected > 0). \
                 If this assertion fails, Container::__lay_out_children is no \
                 longer pre-measuring its child — see \
                 docs/build/phase1.9/p1-9-2-pre-measure-contract.md.",
                controller.offset_signal().get().y
            );
        });
    });
}
