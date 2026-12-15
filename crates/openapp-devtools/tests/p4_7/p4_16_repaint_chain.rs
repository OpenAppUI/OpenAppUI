//! PLAN §8.5 #40 — Repaint Chain causality.
//!
//! The five-question architecture: from a `widget::paint` span, walk
//! the parent chain and surface the `signal::set` events that
//! caused the cascade. PLAN §8.5 #40 asserts the chain-walker
//! correctly reports the triggering signal write.

use openapp_devtools::panes::DirtyDiff;
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

fn alloc_id() -> openapp_trace::SpanId {
    openapp_trace::__alloc_span_id()
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_DISABLE_REPAINT_CHAIN=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DirtyDiff::attributions walks parent chain from widget::paint up to find signal::set emitter span and attributes the dirty mark to the signal_id field
#[test]
fn repaint_chain_attributes_paint_to_triggering_signal() {
    if std::env::var("OPENAPP_DEVTOOLS_DISABLE_REPAINT_CHAIN").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_DEVTOOLS_DISABLE_REPAINT_CHAIN=1 — repaint-chain attribution revert active"
        );
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    // Frame {
    //   handler {
    //     signal::set (signal_id=42)
    //   }
    //   paint::pass {
    //     widget::paint (the widget whose dirty was triggered)
    //   }
    // }
    let frame = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 100,
    });
    let handler = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: handler,
        parent: Some(frame),
        name: "event::handler",
        fields: &[],
        wall_time_ns: 110,
    });
    // signal::set event whose parent is `handler` — that span ID
    // becomes the emitter in DirtyDiff's lookup.
    let sf: [Field<'_>; 1] = [("signal", FieldValue::U64(42))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf,
        wall_time_ns: 115,
    });
    sub.on_trace(Trace::SpanExit {
        id: handler,
        duration_ns: 100,
    });
    // Now a widget::paint whose ancestry includes `handler`.
    let widget_paint = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: widget_paint,
        parent: Some(handler),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 120,
    });
    sub.on_trace(Trace::SpanExit {
        id: widget_paint,
        duration_ns: 50_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: frame,
        duration_ns: 16_000_000,
    });

    let attributions = DirtyDiff.attributions(&sub);
    assert!(
        attributions
            .iter()
            .any(|a| a.id == widget_paint && a.triggering_signal_id == 42),
        "widget::paint must be attributed to signal_id=42; got {attributions:?}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=DirtyDiff::attributions skips paint/layout spans whose ancestry contains no signal::set event
#[test]
fn paints_without_signal_in_ancestry_are_not_attributed() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    let frame = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 100,
    });
    // widget::paint with NO signal::set in ancestry.
    let widget = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: widget,
        parent: Some(frame),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 110,
    });
    sub.on_trace(Trace::SpanExit {
        id: widget,
        duration_ns: 50_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: frame,
        duration_ns: 16_000_000,
    });
    let attributions = DirtyDiff.attributions(&sub);
    assert!(
        attributions.is_empty(),
        "no signal::set in ancestry → zero attributions; got {attributions:?}"
    );
}
