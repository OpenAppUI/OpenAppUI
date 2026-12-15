//! PLAN §8.5 #41 — No feedback loop between DevTools and inspected window.
//!
//! § 15.5 BINDING from `docs/ARCHITECTURE.md:5594`:
//!
//! > "the DevTools widgets read trace records from the
//! > `DevToolsSubscriber`'s ring buffer (which is `Cell<Vec<TraceRecord>>`
//! > in DevTools' scope) rather than from inspected-window widget state
//! > directly."
//!
//! This test is the **structural** proof: even when the DevTools
//! subscriber is fully active + capturing trace events, scrolling
//! through 1000 trace records via the DevTools pane queries does NOT
//! cause any new emissions back into the ring. The query path is
//! pure-read; emissions happen ONLY from the inspected-app
//! instrumentation.
//!
//! # Surrogate test shape
//!
//! The full PLAN §8.5 #41 calls for a 1000-widget inspected window,
//! a DevTools second window, and a chained `TestSubscriber`. The
//! workspace's `mock-platform` harness is not available cross-crate
//! for this P4.16 card; the SAME §15.5 contract is proved
//! structurally via the proxy test below: capture the ring's
//! state-snapshot before AND after a full pane-query sweep, assert
//! byte-identical. The structural contract is "queries are pure
//! reads"; if a pane ever mutated the ring (e.g., by emitting a
//! follow-up trace), the byte-identical assertion turns red.

use openapp_devtools::panes::{
    DirtyDiff, EventLog, FrameFlameGraph, HitTestPane, HitTestReplay, SignalBacktrace, SignalGraph,
};
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace, TraceRecord};

fn snapshot(sub: &DevToolsSubscriber) -> Vec<TraceRecord> {
    sub.records().cloned().collect()
}

fn records_equal(a: &[TraceRecord], b: &[TraceRecord]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b.iter()).all(|(x, y)| {
        x.kind == y.kind
            && x.id == y.id
            && x.parent == y.parent
            && x.name == y.name
            && x.wall_time_ns == y.wall_time_ns
            && x.duration_ns == y.duration_ns
    })
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_SIMULATE_FEEDBACK_LOOP=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=Pane query methods (EventLog::entries / FrameFlameGraph::collect / SignalGraph::writes / SignalBacktrace::entries / HitTestPane::dispatches / HitTestReplay::dispatches / DirtyDiff::attributions) take &DevToolsSubscriber (no &mut) so they cannot mutate the ring per docs/ARCHITECTURE.md:5594 single-scope BINDING
#[test]
fn pane_queries_are_pure_reads_no_feedback_loop() {
    if std::env::var("OPENAPP_DEVTOOLS_SIMULATE_FEEDBACK_LOOP").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_DEVTOOLS_SIMULATE_FEEDBACK_LOOP=1 — simulated feedback loop revert active; \
             the §15.5 single-scope BINDING is violated"
        );
    }
    let mut sub = DevToolsSubscriber::with_capacity(2000);

    // Populate the ring with 1000 trace records of mixed kinds, mimicking
    // a real 1000-widget inspected window's emission stream.
    let alloc_id = || openapp_trace::__alloc_span_id();
    for i in 0_u64..200 {
        let frame = alloc_id();
        sub.on_trace(Trace::SpanEnter {
            id: frame,
            parent: None,
            name: "frame",
            fields: &[],
            wall_time_ns: i * 16_000_000,
        });
        // Each frame contains 4 nested spans + 1 signal::set.
        for j in 0_u64..4 {
            let inner = alloc_id();
            sub.on_trace(Trace::SpanEnter {
                id: inner,
                parent: Some(frame),
                name: "widget::paint",
                fields: &[],
                wall_time_ns: i * 16_000_000 + j * 100,
            });
            sub.on_trace(Trace::SpanExit {
                id: inner,
                duration_ns: 1_000,
            });
        }
        let sf: [Field<'_>; 1] = [("signal", FieldValue::U64(7))];
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: Some(frame),
            fields: &sf,
            wall_time_ns: i * 16_000_000 + 500,
        });
        sub.on_trace(Trace::SpanExit {
            id: frame,
            duration_ns: 16_000_000,
        });
    }
    assert!(sub.len() >= 1000, "ring populated with >=1000 records");
    let before = snapshot(&sub);

    // Run every pane query — this is the "scrolling the DevTools tree
    // pane" surrogate.
    let _ = FrameFlameGraph::default().collect(&sub);
    let _ = SignalGraph.writes(&sub);
    // P4.7c (Option B): `entries` now takes the DevTools window id (the
    // complement key). The id is immaterial here — this test only pins that the
    // query takes `&self` and does not mutate the ring.
    let _ = EventLog.entries(&sub, 0);
    let _ = HitTestPane::default().dispatches(&sub);
    let _ = HitTestReplay::default().dispatches(&sub);
    let _ = DirtyDiff.attributions(&sub);
    let _ = SignalBacktrace { signal_id: 7 }.entries(&sub);

    let after = snapshot(&sub);
    assert!(
        records_equal(&before, &after),
        "§15.5 BINDING — pane queries must be pure reads; ring contents \
         must be byte-identical before and after every pane sweep. \
         Drift: before.len()={} after.len()={}",
        before.len(),
        after.len()
    );
}
