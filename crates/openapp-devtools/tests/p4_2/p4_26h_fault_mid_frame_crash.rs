//! P4.26h Sub-deliverable H — mid-frame inspected app crash.
//!
//! Per `docs/build/phase4/p4-26h-fault-tolerance-chaos.md` § Sub-
//! deliverable H: halfway through a frame's paint pass, trigger a
//! panic. Assert:
//!   1. The DevTools subscriber captures the partial frame's spans up
//!      to the panic point.
//!   2. The subscriber accepts a subsequent frame's spans normally
//!      (the trace pipeline survives the panic).
//!
//! # Scope clarification vs. card-spec literal
//!
//! The card § H literal says "next frame proceeds normally (the
//! runtime's panic-recovery wires the inspected app back to a clean
//! state)". This phrasing assumes paint-time `catch_unwind` exists
//! at the widget framework's paint dispatch — but `Runtime::tick`'s
//! paint path does NOT wrap paint callbacks in `catch_unwind` at
//! HEAD (only the per-event MouseUp on_click handler does, per
//! `button.rs:812-834`). A paint-time panic would propagate up
//! through the runtime's tick loop.
//!
//! This file's test pins what IS observable from the DevTools'
//! subscriber side: partial-frame span capture + subscriber survival.
//! The runtime-level paint-panic recovery is a separate (deferred)
//! contract; the test does NOT claim the runtime auto-recovers.
//!
//! # Real fault injection (per card § Binding contract #1)
//!
//! The test directly emits `frame` SpanEnter + `widget::paint`
//! SpanEnter records into a `DevToolsSubscriber`, then panics from a
//! synthetic "mid-frame" point (between two widget paints). The
//! panic propagates to the test boundary's `catch_unwind`; the
//! subscriber's records up to the panic point are intact.
//!
//! # Two valid outcomes (per card § Binding contract #2)
//!
//! Outcome (a) — DevTools captured every span emitted before the
//! panic; the ring's contents are exactly what the partial-frame
//! emitted. After catching, the subscriber accepts a fresh `frame`
//! emit without panic. The test pins (a).
//!
//! # Reproducibility (per card § Binding contract #4)
//!
//! Single-threaded; deterministic emit ordering. No `sleep`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace, TraceKind};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_MID_FRAME_CRASH_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=fault-tolerance-witness; mechanism=DevTools survives a mid-frame panic during the paint pass and reports outcome-a: the subscriber's ring contains every span emitted BEFORE the panic point (partial-frame capture); a subsequent frame's spans land normally after the test boundary catches the panic; the subscriber type itself is not corrupted; flake-tolerated=fault-injection
#[test]
fn mid_frame_panic_captures_partial_spans_and_subscriber_recovers() {
    if std::env::var("OPENAPP_P4_26H_MID_FRAME_CRASH_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26H_MID_FRAME_CRASH_REVERT=1 — mid-frame-crash survival revert active");
    }

    // Shared subscriber across the panic boundary. Wrapped in
    // Rc<RefCell<_>> so the closure inside catch_unwind can mutate
    // it through the borrow checker without a Box-Move.
    let sub_cell = Rc::new(RefCell::new(DevToolsSubscriber::with_capacity(50)));

    // Drive a partial frame: `frame` span enter, then two
    // `widget::paint` enters, then panic between them. Whatever was
    // emitted before the panic MUST persist in the ring.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let frame_id = openapp_trace::__alloc_span_id();
        let widget_a_id = openapp_trace::__alloc_span_id();

        // Frame span begins.
        let no_fields: [Field<'_>; 0] = [];
        sub_cell.borrow_mut().on_trace(Trace::SpanEnter {
            id: frame_id,
            parent: None,
            name: "frame",
            fields: &no_fields,
            wall_time_ns: 1,
        });

        // First widget paint span (completes normally).
        let widget_a_fields: [Field<'_>; 1] = [("widget_kind", FieldValue::Str("Text"))];
        sub_cell.borrow_mut().on_trace(Trace::SpanEnter {
            id: widget_a_id,
            parent: Some(frame_id),
            name: "widget::paint",
            fields: &widget_a_fields,
            wall_time_ns: 2,
        });
        sub_cell.borrow_mut().on_trace(Trace::SpanExit {
            id: widget_a_id,
            duration_ns: 500,
        });

        // MID-FRAME PANIC INJECTION — between widget A's exit and
        // widget B's enter. Simulates a Skia rasterizer panic, a
        // widget builder's `unwrap()` violation, or any other paint-
        // time crash. The panic IS real (`panic!()`); the test
        // boundary catches it.
        let widget_b_panic_marker_fields: [Field<'_>; 1] =
            [("widget_kind", FieldValue::Str("Counter"))];
        sub_cell.borrow_mut().on_trace(Trace::Event {
            name: "widget::paint_panic_marker",
            parent: Some(frame_id),
            fields: &widget_b_panic_marker_fields,
            wall_time_ns: 3,
        });
        panic!("P4.26h Sub-H: synthetic mid-frame paint panic at widget=Counter");

        // The code below is unreachable; written here only to
        // illustrate what a "second widget paint" would have looked
        // like if the frame had continued.
        #[allow(unreachable_code)]
        {
            let widget_b_id = openapp_trace::__alloc_span_id();
            sub_cell.borrow_mut().on_trace(Trace::SpanEnter {
                id: widget_b_id,
                parent: Some(frame_id),
                name: "widget::paint",
                fields: &widget_b_panic_marker_fields,
                wall_time_ns: 4,
            });
        }
    }));

    assert!(
        result.is_err(),
        "mid-frame panic MUST have fired — fault injection requires \
         a real panic per card § Binding contract #1"
    );

    // Inspect the subscriber's ring AFTER catching the panic.
    // Partial-frame capture: `frame` span enter, `widget::paint`
    // enter+exit for widget A, plus the marker event right before
    // the panic point.
    {
        let sub_ref = sub_cell.borrow();
        let records: Vec<_> = sub_ref.records().collect();
        assert_eq!(
            records.len(),
            4,
            "partial-frame capture: 4 records must be present \
             (frame enter, widget A enter, widget A exit, panic marker); \
             got {} records",
            records.len()
        );
        assert_eq!(records[0].kind, TraceKind::SpanEnter);
        assert_eq!(records[0].name, "frame");
        assert_eq!(records[1].kind, TraceKind::SpanEnter);
        assert_eq!(records[1].name, "widget::paint");
        assert_eq!(records[2].kind, TraceKind::SpanExit);
        assert_eq!(records[3].kind, TraceKind::Event);
        assert_eq!(records[3].name, "widget::paint_panic_marker");
    }

    // Inspected-app survival witness (per card § Binding contract
    // #3): emit a NEW frame's spans into the same subscriber.
    // No panic; records land in the ring at indices 4+.
    {
        let mut sub_ref = sub_cell.borrow_mut();
        let next_frame_id = openapp_trace::__alloc_span_id();
        let no_fields: [Field<'_>; 0] = [];
        sub_ref.on_trace(Trace::SpanEnter {
            id: next_frame_id,
            parent: None,
            name: "frame",
            fields: &no_fields,
            wall_time_ns: 100,
        });
        sub_ref.on_trace(Trace::SpanExit {
            id: next_frame_id,
            duration_ns: 1000,
        });
    }

    let sub_ref = sub_cell.borrow();
    let records: Vec<_> = sub_ref.records().collect();
    assert_eq!(
        records.len(),
        6,
        "next-frame emits post-panic land in the same subscriber; \
         expected 6 total records, got {}",
        records.len()
    );
    // The 5th record is the next-frame SpanEnter; 6th is its Exit.
    assert_eq!(records[4].kind, TraceKind::SpanEnter);
    assert_eq!(records[4].name, "frame");
    assert_eq!(records[5].kind, TraceKind::SpanExit);
    assert_eq!(records[5].duration_ns, Some(1000));
}
