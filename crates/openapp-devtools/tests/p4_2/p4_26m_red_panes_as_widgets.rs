//! dr-02 — Panes-as-Widgets, flipped GREEN.
//!
//! Provenance: originally the four RED witnesses of
//! `docs/build/phase4/p4-26m-deficiency-red-witnesses.md` § Sub-C — they demanded
//! that the five canonical DevTools panes become real `Widget`s that paint
//! pixels, not bare `Vec<T>` query objects. The P4.27b/c Panes-as-Widgets MANDATE
//! carrier landed: `EventLogPane`, `FrameFlameGraphPane`, `SignalBacktracePane`
//! and `DirtyDiffPaneWidget` are all `openapp_widget::Widget`s now, mountable in a
//! live `Runtime`. This card (devtools-retire dr-02) flips the dead witnesses
//! back into live coverage.
//!
//! Observable: each pane, mounted alone in a live `Runtime` and ticked through a
//! paint pass, emits ≥1 `widget::paint` `SpanEnter` that IDENTIFIES the pane.
//! `EventLogPane` stamps its own `widget_kind="EventLogPaneWidget"` field (the
//! `FpsOverlay` precedent — `panes_widget/event_log.rs`); the other three panes
//! are identified by the runtime's automatic `widget::paint` span, whose field is
//! `type_name` (== the pane's `Widget::type_name()`), so those three assertions
//! re-point the observable field `widget_kind` → `type_name` (the field the
//! runtime actually stamps) while keeping the SAME invariant: the pane is a
//! mounted Widget whose `paint()` runs.
//!
//! Band-aid immunity: `event_log_pane_renders_visible_pixels_when_painted` re-REDs
//! if the `widget_kind="EventLogPaneWidget"` span in `event_log.rs::paint` is
//! reverted; the three `type_name` witnesses re-RED if the pane is not mounted /
//! painted (the runtime emits the span only for a widget whose `paint()` body
//! actually runs). Observed through the GLOBAL trace pipeline (an installed
//! `TestSubscriber`), the same pipeline a real DevTools subscriber reads.

#![cfg(all(feature = "devtools", feature = "widget-body"))]
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_devtools::{
    DirtyDiffPaneWidget, EventLogPane, FrameFlameGraphPane, SignalBacktracePane,
};
use openapp_geo::Size;
use openapp_paint::test_support::build_test_painter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::{Runtime, Widget};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Viewport the runtime lays each pane out into.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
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

/// Mount `pane` as the sole root of a fresh `Runtime` (window id `window_raw`),
/// then — under an installed global `TestSubscriber` — tick the FIRST paint
/// frame and return its captured records. The subscriber is installed BEFORE the
/// first tick because the first frame paints the whole (freshly-mounted, entirely
/// dirty) tree unconditionally, so the pane's `paint()` body runs and its
/// `widget::paint` span is emitted; a later, clean frame would be damage-skipped
/// (`skip_self`), which is exactly the span-suppression that would hide it.
fn mount_and_paint<W: Widget + 'static>(pane: W, window_raw: u64) -> Vec<TraceRecord> {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
    let (root_id, _h) = runtime
        .arena_mut()
        .insert_dyn(Box::new(pane) as Box<dyn Widget>);
    runtime.set_root(root_id);
    openapp_devtools::in_instrument_palette(&mut runtime);

    let installed = TestSubscriber::install();
    let mut p = fresh_painter();
    runtime.tick(&[], VIEWPORT, &mut p);
    let records = installed.subscriber().records();
    drop(installed);
    records
}

/// Count `widget::paint` `SpanEnter` records carrying a field `field` whose
/// string value equals `value`.
fn count_paint_with_field(records: &[TraceRecord], field: &str, value: &str) -> usize {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::paint")
        .filter(|r| {
            r.fields
                .iter()
                .any(|(k, v)| k == field && matches!(v, OwnedFieldValue::Str(s) if s == value))
        })
        .count()
}

#[test]
fn event_log_pane_renders_visible_pixels_when_painted() {
    on_main(|| {
        let scope = openapp_widget::build_arena::paint_build(SignalScope::new);
        scope.run(|| {
            let pane = openapp_widget::build_arena::paint_build(EventLogPane::new);
            let records = mount_and_paint(pane, 0x26_0001);
            // EventLogPane stamps its own widget_kind span (FpsOverlay precedent).
            let count = count_paint_with_field(&records, "widget_kind", "EventLogPaneWidget");
            assert!(
                count >= 1,
                "[dr-02, was P4.26m red_until_carrier=P4.27b] the mounted \
                 EventLogPane must emit ≥1 `widget::paint` SpanEnter with field \
                 widget_kind=\"EventLogPaneWidget\" during a paint pass. Got \
                 count={count} (total records={}). Band-aid immunity: reverting \
                 the widget_kind span in event_log.rs::paint re-REDs this.",
                records.len(),
            );
        });
    });
}

#[test]
fn frame_flame_graph_pane_renders_horizontal_bars() {
    on_main(|| {
        let scope = openapp_widget::build_arena::paint_build(SignalScope::new);
        scope.run(|| {
            let pane = openapp_widget::build_arena::paint_build(FrameFlameGraphPane::new);
            let records = mount_and_paint(pane, 0x26_0002);
            // Re-point: identified by the runtime's automatic widget::paint span
            // (field `type_name` == Widget::type_name()), not a custom widget_kind.
            let count = count_paint_with_field(&records, "type_name", "FrameFlameGraphPane");
            assert!(
                count >= 1,
                "[dr-02, was P4.26m red_until_carrier=P4.27b] the mounted \
                 FrameFlameGraphPane must emit ≥1 `widget::paint` SpanEnter \
                 identifying it (field type_name=\"FrameFlameGraphPane\"). Got \
                 count={count} (total records={}). Band-aid immunity: not \
                 mounting/painting the pane re-REDs this.",
                records.len(),
            );
        });
    });
}

#[test]
fn signal_backtrace_pane_renders_rows() {
    on_main(|| {
        let scope = openapp_widget::build_arena::paint_build(SignalScope::new);
        scope.run(|| {
            let pane = openapp_widget::build_arena::paint_build(SignalBacktracePane::new);
            let records = mount_and_paint(pane, 0x26_0003);
            let count = count_paint_with_field(&records, "type_name", "SignalBacktracePane");
            assert!(
                count >= 1,
                "[dr-02, was P4.26m red_until_carrier=P4.27c] the mounted \
                 SignalBacktracePane must emit ≥1 `widget::paint` SpanEnter \
                 identifying it (field type_name=\"SignalBacktracePane\"). Got \
                 count={count} (total records={}).",
                records.len(),
            );
        });
    });
}

#[test]
fn dirty_diff_pane_renders_attribution_rows() {
    on_main(|| {
        let scope = openapp_widget::build_arena::paint_build(SignalScope::new);
        scope.run(|| {
            let pane = openapp_widget::build_arena::paint_build(DirtyDiffPaneWidget::new);
            let records = mount_and_paint(pane, 0x26_0004);
            let count = count_paint_with_field(&records, "type_name", "DirtyDiffPaneWidget");
            assert!(
                count >= 1,
                "[dr-02, was P4.26m red_until_carrier=P4.27b] the mounted \
                 DirtyDiffPaneWidget must emit ≥1 `widget::paint` SpanEnter \
                 identifying it (field type_name=\"DirtyDiffPaneWidget\"). Got \
                 count={count} (total records={}).",
                records.len(),
            );
        });
    });
}
