//! dr-02 — DevTools × ScrollArea cross-cut.
//!
//! Provenance: originally the two RED witnesses of
//! `docs/build/phase4/p4-26n-b-cross-cuts-and-accuracy.md` § Sub-H
//! (red_until_carrier=P4.27b), demanding that the EventLog + FrameFlameGraph
//! panes compose with `ScrollArea`.
//!
//! - `event_log_pane_content_scrolls_on_overflow` — **flipped GREEN**. The
//!   P4.27b carrier landed: `EventLogPane` wraps its `VirtualList` in a
//!   single-translate `ScrollArea` (`panes_widget/event_log.rs`) that emits the
//!   `scroll_area::scroll` trace on a wheel, and the pane stamps its own
//!   `widget_kind="EventLogPaneWidget"` paint span. Mounted in a live `Runtime`,
//!   a wheel over the seeded-to-overflow pane produces both observables in the
//!   GLOBAL trace pipeline (the same twin as `behav_p65_event_log_pane_scroll_
//!   pipeline.rs`). Band-aid immunity: reverting the ScrollArea wrapper drops the
//!   scroll trace; reverting the `widget_kind` span drops the pane-paint count.
//!
//! - `flame_graph_pane_horizontal_scroll_on_overflow` — mounts real timed
//!   frames in Timeline mode, scrolls them through the canonical ScrollArea
//!   input engine, and pins both exact pixel displacement and its horizontal
//!   `scroll_area::scroll` attribution.

#![cfg(all(feature = "devtools", feature = "widget-body"))]
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use common::flame_witness::FlameWitnessHarness;
use openapp_devtools::EventLogPane;
use openapp_geo::{Point, Size};
use openapp_paint::test_support::build_test_painter;
use openapp_platform::{ScrollPhase, WindowId};
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind};
use openapp_widget::{Runtime, UiEvent, Widget};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Viewport small enough that the seeded rows overflow it (real scroll range).
const VIEWPORT: Size = Size {
    width: 400.0,
    height: 120.0,
};

/// A throwaway raster painter so `tick`'s paint pass has somewhere to draw.
fn fresh_painter() -> openapp_paint::SkiaPainter<'static> {
    let info =
        skia_safe::ImageInfo::new_n32_premul((VIEWPORT.width as i32, VIEWPORT.height as i32), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    build_test_painter(surface)
}

// dr-02 flip — the P4.27b EventLog×ScrollArea composition, exercised through a
// live Runtime + the global trace pipeline (see banner).
#[test]
fn event_log_pane_content_scrolls_on_overflow() {
    on_main(|| {
        let scope = openapp_widget::build_arena::paint_build(SignalScope::new);
        scope.run(|| {
            let mut pane = openapp_widget::build_arena::paint_build(EventLogPane::new);
            // Seed more rows than fit the viewport so the wheel has real range.
            for i in 0..1000 {
                pane.push_row(format!("[{i}] kind=Event name=signal::set {{seq={i}}}"));
            }

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4E_0001).unwrap()));
            let (pane_id, _h) = runtime
                .arena_mut()
                .insert_dyn(Box::new(pane) as Box<dyn Widget>);
            runtime.set_root(pane_id);
            openapp_devtools::in_instrument_palette(&mut runtime);

            // Two warm-up frames so the FillWidthHost width converges and the
            // ScrollArea's viewport/content sizes are live for the wheel clamp.
            for _ in 0..2 {
                let mut p = fresh_painter();
                runtime.tick(&[], VIEWPORT, &mut p);
            }

            // Install the global sink AFTER warm-up so the captured stream is
            // clean, then tick one frame carrying a vertical wheel at the
            // actual scrolling body center (deep inside the pane → its ScrollArea consumes
            // it). The paint frame runs the pane's paint() (widget_kind span) and
            // the wheel makes the wrapping ScrollArea emit scroll_area::scroll.
            let scroll_point = common::event_log_probe::scroll_body_center(&runtime);
            let installed = TestSubscriber::install();
            {
                let mut p = fresh_painter();
                runtime.tick(
                    &[UiEvent::Scroll {
                        pos: scroll_point,
                        delta_x: 0.0,
                        delta_y: 40.0,
                        modifiers: Default::default(),
                        phase: ScrollPhase::Moved,
                    }],
                    VIEWPORT,
                    &mut p,
                );
            }
            let records = installed.subscriber().records();
            drop(installed);

            let pane_paints = records
                .iter()
                .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::paint")
                .filter(|r| {
                    r.fields.iter().any(|(k, v)| {
                        k == "widget_kind"
                            && matches!(v, OwnedFieldValue::Str(s) if s == "EventLogPaneWidget")
                    })
                })
                .count();
            let scroll_events = records
                .iter()
                .filter(|r| r.kind == TraceKind::Event && r.name == "scroll_area::scroll")
                .count();

            assert!(
                pane_paints >= 1 && scroll_events >= 1,
                "[dr-02, was P4.26n-b red_until_carrier=P4.27b] EventLog Pane must \
                 compose with ScrollArea: ≥1 EventLogPaneWidget paint AND ≥1 \
                 scroll_area::scroll Event after a wheel on the overflowing pane. \
                 Got pane_paints={pane_paints} scroll_events={scroll_events} \
                 (total records={}). Band-aid immunity: reverting the ScrollArea \
                 wrapper or the widget_kind span re-REDs this.",
                records.len(),
            );
        });
    });
}

// The real Timeline viewport grows with captured frame count and routes
// horizontal input through the canonical ScrollArea engine.
#[test]
fn flame_graph_pane_horizontal_scroll_on_overflow() {
    on_main(|| {
        let _clock = openapp_trace::__freeze_clock_for_test(1_000_000, 1_000_000);
        let mut h = common::flame_witness::new_pane_harness(60);
        for _ in 0..40 {
            h.tick();
        }
        fn bars(
            h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
        ) -> Vec<openapp_devtools::PaintedBar> {
            let r = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = r.arena();
            let pane = (arena.get(r.root().unwrap()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_devtools::FrameFlameGraphPane>()
                .unwrap();
            pane.painted_bars_detailed()
        }
        {
            let r = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = r.arena();
            let pane = (arena.get(r.root().unwrap()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_devtools::FrameFlameGraphPane>()
                .unwrap();
            pane.set_flame_mode(openapp_devtools::FlameMode::Timeline);
        }
        h.tick();
        let before = bars(&h);
        let target = before
            .iter()
            .find(|b| b.depth == 0)
            .expect("real frame bar")
            .clone();
        let trace = TestSubscriber::install();
        h.tick_with_events(&[UiEvent::Scroll {
            pos: Point::new(200.0, 200.0),
            delta_x: 120.0,
            delta_y: 0.0,
            modifiers: Default::default(),
            phase: ScrollPhase::Moved,
        }]);
        let after = bars(&h);
        let moved = after
            .iter()
            .find(|b| b.id == target.id)
            .expect("same captured frame remains");
        assert!(
            (moved.rect.origin.x - (target.rect.origin.x - 120.0)).abs() < 0.5,
            "horizontal wheel must actually translate the recorded painted frame by its offset"
        );
        let records = trace.subscriber().records();
        assert!(
            records.iter().any(|r| r.name == "scroll_area::scroll"
                && r.fields.iter().any(|(k, v)| k == "axis"
                    && matches!(v, OwnedFieldValue::Str(axis) if axis == "horizontal"))),
            "canonical ScrollArea must report the actual horizontal move"
        );
        assert!(
            records
                .iter()
                .any(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::paint"),
            "the scrolling pane must really repaint"
        );
    });
}
