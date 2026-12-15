//! §3.9 ScrollArea — CONFORMANCE: production-reach shape.
//!
//! NORMATIVE SPEC: `docs/ARCHITECTURE.md` §3.9 lines 1156-1161:
//!   "Production reach: P1.8.6 widget-showcase Section 5 (real ScrollArea
//!    wrapping 100-item Column) + `phase1_8_demo_apps_ship_gate.rs`."
//!
//! The named production callers live outside this crate (the
//! `examples/widget-showcase` binary + the workspace-root
//! `tests/phase1_8_demo_apps_ship_gate.rs`), so this in-crate conformance
//! test pins the doc-asserted CANONICAL PRODUCTION SHAPE itself: a real
//! `scroll_area(column((0..100).map(...)))` with the
//! `ScrollArea::controller()` accessor bound (the AP#11 production-
//! caller piece used verbatim by widget-showcase Section 5,
//! `examples/widget-showcase/src/lib.rs:767-771`), built into a real
//! ScrollArea that lays out + scrolls.
//!
//! GREEN: the showcase shape compiles + works against the live API.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, UiEvent, Widget};
use openapp_widgets::{column, scroll_area, text, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 300.0,
    height: 200.0,
};

/// A throwaway raster painter so `Runtime::tick`'s paint pass has a real
/// surface to draw into. We inspect the controller offset / content_size,
/// not pixels, so any in-bounds raster painter is sufficient. Mirrors the
/// `fresh_painter()` SSOT in `hscroll_d1_wheel_2d_input.rs`.
fn fresh_painter() -> openapp_paint::SkiaPainter<'static> {
    let info =
        skia_safe::ImageInfo::new_n32_premul((VIEWPORT.width as i32, VIEWPORT.height as i32), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    openapp_paint::test_support::build_test_painter(surface)
}

/// §3.9 lines 1156-1161: the production-reach shape — a real ScrollArea
/// wrapping a 100-item Column, with a bound controller — must build, lay
/// out, paint, and scroll via a synthetic event. This is the verbatim
/// widget-showcase Section 5 shape (AP#11 production caller).
///
/// **hscroll-D1 arena seam (4dfaeb64b / 9b1a856e4) — driven the production
/// way.** A bare `area.layout()`/`area.paint()` no longer seeds
/// `content_size` (the widget's `paint()` body draws nothing and only
/// commits `viewport_size`/`last_bounds`; the inner content is solved as a
/// separate `MaxContent × MaxContent` root and committed ONCE per pass by
/// `commit_scroll_content_size` during the arena commit walk — `scroll.rs`),
/// and a bare `area.handle()` cannot reach a never-painted `last_bounds`. So
/// we drive the REAL production loop via `Runtime::tick`: the warmup tick
/// lays out + paints (genuinely SOLVING the 100-item Column extent into the
/// bound controller's `content_size`, seeding `viewport_size`/`last_bounds`),
/// and the wheel tick hit-tests the scroll position into the registered
/// ScrollArea and dispatches the event to its `handle`. The shared
/// (`with_controller`) observer then sees the live `content_size`/`offset`.
/// This is the SSOT established by `hscroll_d1_wheel_2d_input.rs` +
/// `par_p415_scrollarea_content_root_parity.rs`.
#[test]
fn production_showcase_section5_shape_builds_and_scrolls() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The widget-showcase Section 5 shape (lib.rs:763-771):
            let mut list = column();
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x53_30_09).unwrap()));
            for i in 1..=100_i32 {
                list = runtime.scope_run(|| list.child(text(format!("Item {i}"))));
            }
            // AP#11 production-caller piece — bind the controller before build
            // so the (arena-owned) area's live state is observable.
            let controller = ScrollController::new();
            let observer = controller.clone();
            let area = runtime.scope_run(|| scroll_area(list).with_controller(controller));

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            // Warmup tick — layout + paint solve + commit content_size and seed
            // viewport_size/last_bounds the production way.
            {
                let mut p = fresh_painter();
                runtime.tick(&[], VIEWPORT, &mut p);
            }

            // 100 items must overflow the 200px viewport.
            assert!(
                observer.content_size_signal().get().height > VIEWPORT.height,
                "§3.9 production-reach: a 100-item Column inside a ScrollArea \
                 must overflow the viewport (content {} > viewport {}).",
                observer.content_size_signal().get().height,
                VIEWPORT.height
            );

            // PRE: offset starts at 0.
            assert_eq!(
                observer.offset_signal().get().y,
                0.0,
                "§3.9 production-reach: offset must start at 0 before any wheel."
            );

            // A wheel event scrolls it (the production scroll path works). The
            // tick hit-tests the position into the registered ScrollArea and
            // dispatches the wheel to its `handle` — the real production loop.
            {
                let mut p = fresh_painter();
                runtime.tick(
                    &[UiEvent::Scroll {
                        phase: openapp_platform::ScrollPhase::Moved,
                        pos: Point::new(150.0, 100.0),
                        delta_x: 0.0,
                        delta_y: 60.0,
                        modifiers: Default::default(),
                    }],
                    VIEWPORT,
                    &mut p,
                );
            }

            // The bound controller observes the scroll (shared identity). A
            // +60 notch is within the 100-item range, so the offset lands at
            // exactly 60.
            assert_eq!(
                observer.offset_signal().get().y,
                60.0,
                "§3.9 production-reach: a wheel scroll must advance the \
                 builder-bound controller's offset (showcase Section 5 wires \
                 wheel/keyboard/drag through the runtime). Got {}.",
                observer.offset_signal().get().y
            );
        });
    });
}
