//! P4.26d Sub-deliverable G — `SignalGraph` exhaustive data-correctness.
//!
//! Field-precise assertions on every `SignalGraph::writes(&sub)`
//! return value. Pins:
//! 1. Writes returned in ring (oldest-first FIFO) order; emitted at
//!    known wall_time_ns values, returned order matches.
//! 2. No filter — all signal_ids visible in the same query (10
//!    distinct signal_ids → 10 entries in the returned vector).

use std::collections::BTreeSet;

use openapp_devtools::panes::SignalGraph;
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_SIGNAL_GRAPH_ORDER_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalGraph::writes returns writes in DevToolsSubscriber ring FIFO order (oldest-first by wall_time_ns) when multiple signal::set events are emitted
#[test]
fn writes_returned_in_time_order() {
    if std::env::var("OPENAPP_P4_26D_SIGNAL_GRAPH_ORDER_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_SIGNAL_GRAPH_ORDER_REVERT=1 — signal-graph order revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);
    // Emit 4 writes with strictly increasing wall_time_ns to the same
    // signal_id to verify ordering independent of signal_id.
    for (i, wall) in [(7_u64, 100_u64), (7, 200), (7, 300), (7, 400)] {
        let fields: [Field<'_>; 1] = [("signal", FieldValue::U64(i))];
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &fields,
            wall_time_ns: wall,
        });
    }
    let writes = SignalGraph.writes(&sub);
    assert_eq!(writes.len(), 4);
    // Field-precise: wall_time_ns in strict insertion order.
    assert_eq!(writes[0].wall_time_ns, 100);
    assert_eq!(writes[1].wall_time_ns, 200);
    assert_eq!(writes[2].wall_time_ns, 300);
    assert_eq!(writes[3].wall_time_ns, 400);
    // All four are the same signal_id=7.
    for w in &writes {
        assert_eq!(w.signal_id, 7);
        assert_eq!(w.parent, None);
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_SIGNAL_GRAPH_ALL_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalGraph::writes applies no signal_id filter — every signal::set event in the ring surfaces in the returned vector regardless of signal_id
#[test]
fn all_signals_visible_no_filter() {
    if std::env::var("OPENAPP_P4_26D_SIGNAL_GRAPH_ALL_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_SIGNAL_GRAPH_ALL_REVERT=1 — signal-graph all-signals revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);
    // 10 distinct signal_ids, one write each.
    for sid in 0_u64..10 {
        let fields: [Field<'_>; 1] = [("signal", FieldValue::U64(sid))];
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &fields,
            wall_time_ns: 1000 + sid,
        });
    }
    let writes = SignalGraph.writes(&sub);
    assert_eq!(writes.len(), 10, "10 distinct signal_ids → 10 writes");
    // Field-precise: at each insertion index i, signal_id = i and
    // wall_time_ns = 1000 + i.
    for (i, w) in writes.iter().enumerate() {
        assert_eq!(w.signal_id, i as u64);
        assert_eq!(w.wall_time_ns, 1000 + i as u64);
    }
    // The set of distinct signal_ids covers {0..=9} exactly.
    let ids: BTreeSet<u64> = writes.iter().map(|w| w.signal_id).collect();
    let expected: BTreeSet<u64> = (0_u64..10).collect();
    assert_eq!(ids, expected);
}
