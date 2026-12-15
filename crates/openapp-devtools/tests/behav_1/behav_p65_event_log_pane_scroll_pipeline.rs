//! Behavioral acceptance — phase6.5-devtools-scroll p6-5-02 (the production
//! pane greens BOTH gate dimensions through the GLOBAL trace pipeline).
//!
//! The pre-written cross-cut gate
//! (`p4_26n_b_red_cross_cut_scrollarea.rs::event_log_pane_content_scrolls_on_overflow`)
//! asserts `pane_paints >= 1` (`widget::paint` SpanEnter, field
//! `widget_kind=="EventLogPaneWidget"`) AND `scroll_events >= 1`
//! (`scroll_area::scroll` Event) — but it observes a DETACHED
//! `DevToolsSubscriber` that is NEVER installed in the global trace slot AND a
//! headless `open_devtools_window` that returns `Err(RuntimeUnavailable)` (no
//! dispatcher), so neither a real paint nor a real wheel reaches its `sub`. That
//! detached-subscriber / global-pipeline observability is the SEPARATE P4.27b
//! dimension the gate's `red_until_carrier=P4.27b` pointer tracks; the gate is
//! REGISTERED, NOT MODIFIED, and stays RED until that observability lands.
//!
//! THIS test proves p6-5-02's production wiring genuinely greens BOTH gate
//! dimensions through the CORRECT (global) pipeline — so the gate's RED is the
//! detached-observation gap, NOT a wiring defect. It mounts the REAL
//! `EventLogPane` in a live `openapp_widget::Runtime`, installs an
//! `openapp_trace::TestSubscriber` as the genuine global trace sink (the same
//! pipeline a real DevTools subscriber reads), ticks a paint frame + a wheel,
//! and asserts the sink captured:
//!
//!   (1) ≥1 `widget::paint` SpanEnter with field `widget_kind=="EventLogPaneWidget"`
//!       — the pane's net-new paint span (p6-5-02, mirroring the `FpsOverlay`
//!       precedent); AND
//!   (2) ≥1 `scroll_area::scroll` Event with `axis=="vertical"` — emitted by the
//!       pane's wrapping single-translate ScrollArea on the wheel (p6-5-01's B3
//!       trace, consumed here through the composition).
//!
//! AP#18 revert-replay: reverting the `widget_kind="EventLogPaneWidget"` span →
//! (1) re-REDs; reverting the ScrollArea wrapper (so no wheel emit) → (2)
//! re-REDs.
//!
//! Run (single named target; the devtools features are required):
//! ```text
//! cargo test -p openapp-devtools --features devtools,widget-body \
//!   --test behav_p65_event_log_pane_scroll_pipeline
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_devtools::EventLogPane;
use openapp_geo::Size;
use openapp_paint::test_support::build_test_painter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind};
use openapp_widget::{Runtime, UiEvent, Widget};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Viewport the runtime lays the pane out into — small enough that the seeded
/// rows overflow it (so the vertical axis has real scroll range + the wheel
/// advances the offset past 0).
const VIEWPORT: Size = Size {
    width: 400.0,
    height: 120.0,
};

/// A throwaway raster painter so `tick`'s paint pass has somewhere to draw — we
/// inspect the captured trace records, not pixels.
fn fresh_painter() -> openapp_paint::SkiaPainter<'static> {
    let info =
        skia_safe::ImageInfo::new_n32_premul((VIEWPORT.width as i32, VIEWPORT.height as i32), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    build_test_painter(surface)
}

// SEAM-TEST-TAXONOMY: cell=panes/p6-5-02; kind=behavioral-acceptance;
//   mechanism=the production EventLogPane, mounted in a live Runtime, emits a
//   widget::paint span with widget_kind="EventLogPaneWidget" on paint AND its
//   wrapping single-translate ScrollArea emits scroll_area::scroll on a wheel —
//   both observed in the global TestSubscriber sink (the pipeline a real
//   DevTools subscriber reads). This is the global-pipeline twin of the gate's
//   detached-subscriber observation.
#[test]
fn event_log_pane_emits_pane_paint_and_scroll_trace_in_global_pipeline() {
    on_main(|| {
        let scope = openapp_widget::build_arena::paint_build(SignalScope::new);
        scope.run(|| {
            // Build the real pane and seed it with enough rows to overflow the
            // viewport (so the wheel has real scroll range). `push_row` is the
            // production incremental entrypoint.
            let mut pane = openapp_widget::build_arena::paint_build(EventLogPane::new);
            for i in 0..200 {
                pane.push_row(format!("[{i}] kind=Event name=signal::set {{seq={i}}}"));
            }

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x65_0002).unwrap()));
            let (pane_id, _h) = runtime
                .arena_mut()
                .insert_dyn(Box::new(pane) as Box<dyn Widget>);
            runtime.set_root(pane_id);
            openapp_devtools::in_instrument_palette(&mut runtime);

            // Warmup tick — layout + paint populate the ScrollArea's
            // viewport_size / content_size / last_bounds (and the FillWidthHost
            // resolves its definite width from the now-known viewport) so the
            // wheel hit-test + offset clamp are live. BEFORE the subscriber
            // install so the warmup frame's traces are not counted.
            {
                let mut p = fresh_painter();
                runtime.tick(&[], VIEWPORT, &mut p);
            }
            // A second warmup so the FillWidthHost's measure_context picks up the
            // viewport width committed by the first paint (the width converges
            // over one extra solve), guaranteeing the VirtualList paints rows.
            {
                let mut p = fresh_painter();
                runtime.tick(&[], VIEWPORT, &mut p);
            }

            // Install the global trace sink AFTER warmup so the captured stream
            // starts at zero. Held alive until the end (its Drop restores the
            // prior slot on this same on_main worker per the trace
            // thread-affinity contract).
            let scroll_point = common::event_log_probe::scroll_body_center(&runtime);
            let installed = TestSubscriber::install();

            // One paint frame + one vertical wheel notch at the viewport
            // centroid (deep inside the registered pane → its wrapping
            // ScrollArea consumes the wheel). Positive delta_y = scroll down.
            {
                let mut p = fresh_painter();
                runtime.tick(
                    &[UiEvent::Scroll {
                        pos: scroll_point,
                        delta_x: 0.0,
                        delta_y: 40.0,
                        modifiers: Default::default(),
                        phase: openapp_platform::ScrollPhase::Moved,
                    }],
                    VIEWPORT,
                    &mut p,
                );
            }

            let records = installed.subscriber().records();

            // ── (1) pane_paints — the EventLogPaneWidget paint span ──────────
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
            assert!(
                pane_paints >= 1,
                "[phase6.5-devtools-scroll p6-5-02] the mounted EventLogPane must \
                 emit ≥1 `widget::paint` SpanEnter with field \
                 widget_kind=\"EventLogPaneWidget\" during a paint pass (the gate's \
                 `pane_paints` dimension, observed in the GLOBAL pipeline). Got \
                 pane_paints={pane_paints} (total records={}). AP#18: reverting the \
                 widget_kind span re-REDs this.",
                records.len(),
            );

            // ── (2) scroll_events — the wrapping ScrollArea's B3 wheel trace ──
            let scroll_events = records
                .iter()
                .filter(|r| r.kind == TraceKind::Event && r.name == "scroll_area::scroll")
                .filter(|r| {
                    r.fields.iter().any(|(k, v)| {
                        k == "axis" && matches!(v, OwnedFieldValue::Str(s) if s == "vertical")
                    })
                })
                .count();
            assert!(
                scroll_events >= 1,
                "[phase6.5-devtools-scroll p6-5-02] a wheel over the mounted \
                 EventLogPane must make its wrapping single-translate ScrollArea \
                 emit ≥1 `scroll_area::scroll` Event with axis=\"vertical\" (the \
                 gate's `scroll_events` dimension via p6-5-01's B3 trace, consumed \
                 through the composition). Got scroll_events={scroll_events} (total \
                 records={}). AP#18: reverting the ScrollArea wrapper re-REDs this.",
                records.len(),
            );

            drop(installed);
        });
    });
}
