//! PLAN §8.5 #54 — Dirty Diff attribution (audit-DT-1 promoted pane).
//!
//! Asserts:
//! 1. The Dirty Diff pane attributes per-widget paint cascades to the
//!    signal::set events whose write triggered them.
//! 2. Multiple signals writing in the same handler produce multiple
//!    attribution entries (one per signal).
//! 3. The two pivot views (by widget id / by signal id) compose
//!    over the same attribution vector.

use openapp_devtools::panes::DirtyDiff;
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

fn alloc_id() -> openapp_trace::SpanId {
    openapp_trace::__alloc_span_id()
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_DIRTY_DIFF_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DirtyDiff::attributions reports one entry per (paint span, signal_id) pair when multiple signal::set events fire in the paint's ancestry
#[test]
fn dirty_diff_emits_one_attribution_per_signal_per_paint() {
    if std::env::var("OPENAPP_DEVTOOLS_DIRTY_DIFF_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_DEVTOOLS_DIRTY_DIFF_REVERT=1 — dirty-diff attribution revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    // handler {
    //   signal::set(7)
    //   signal::set(8)
    // }
    // widget::paint with parent = handler
    let handler = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: handler,
        parent: None,
        name: "event::handler",
        fields: &[],
        wall_time_ns: 100,
    });
    let sf7: [Field<'_>; 1] = [("signal", FieldValue::U64(7))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf7,
        wall_time_ns: 110,
    });
    let sf8: [Field<'_>; 1] = [("signal", FieldValue::U64(8))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf8,
        wall_time_ns: 120,
    });
    sub.on_trace(Trace::SpanExit {
        id: handler,
        duration_ns: 100,
    });
    let paint = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint,
        parent: Some(handler),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 200,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint,
        duration_ns: 1_000,
    });

    let attrs = DirtyDiff.attributions(&sub);
    let to_seven: Vec<_> = attrs
        .iter()
        .filter(|a| a.id == paint && a.triggering_signal_id == 7)
        .collect();
    let to_eight: Vec<_> = attrs
        .iter()
        .filter(|a| a.id == paint && a.triggering_signal_id == 8)
        .collect();
    assert_eq!(to_seven.len(), 1, "one attribution to signal=7");
    assert_eq!(to_eight.len(), 1, "one attribution to signal=8");
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=DirtyDiff::attributions covers the ADR §(g) per-node layout::commit spans symmetric with widget::paint
// P4.15.17 — re-anchored from the retired per-widget `widget::layout` span to
// the ADR §(g) per-node `layout::commit` span (assertion strength unchanged:
// the layout-span coverage seam still pins that the collector attributes the
// layout-phase span symmetric with paint).
#[test]
fn dirty_diff_covers_layout_spans() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    let handler = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: handler,
        parent: None,
        name: "event::handler",
        fields: &[],
        wall_time_ns: 100,
    });
    let sf: [Field<'_>; 1] = [("signal", FieldValue::U64(42))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf,
        wall_time_ns: 110,
    });
    sub.on_trace(Trace::SpanExit {
        id: handler,
        duration_ns: 100,
    });
    let layout = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: layout,
        parent: Some(handler),
        name: "layout::commit",
        fields: &[],
        wall_time_ns: 200,
    });
    sub.on_trace(Trace::SpanExit {
        id: layout,
        duration_ns: 1_000,
    });

    let attrs = DirtyDiff.attributions(&sub);
    assert!(
        attrs
            .iter()
            .any(|a| a.id == layout && a.name == "layout::commit" && a.triggering_signal_id == 42),
        "layout::commit attribution missing"
    );
}
