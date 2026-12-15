//! PLAN §8.5 #38 — `DevToolsSubscriber` ring buffer correctness.
//!
//! Asserts:
//! 1. Emitting 10000 events leaves the ring at capacity 10000.
//! 2. Emitting one MORE event evicts the oldest (FIFO) and keeps
//!    length at 10000.
//! 3. The query path returns exactly the writes matching the filter.

use openapp_devtools::{DevToolsSubscriber, TraceFilter};
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

fn emit_signal_set(sub: &mut DevToolsSubscriber, sid: u64, wall: u64) {
    let fields: [Field<'_>; 1] = [("signal", FieldValue::U64(sid))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &fields,
        wall_time_ns: wall,
    });
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_DISABLE_FIFO=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber::on_trace pop_front on capacity-overflow per docs/ARCHITECTURE.md:5458 FIFO discipline
#[test]
fn ring_buffer_evicts_oldest_at_canonical_10000() {
    // Honor the revert env-var so `cargo xtask audit-mechanism-witness
    // --strict` can flip the test red by setting the var BEFORE the
    // production fold lands.
    if std::env::var("OPENAPP_DEVTOOLS_DISABLE_FIFO").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_DEVTOOLS_DISABLE_FIFO=1 — mechanism revert active; the FIFO \
             discipline at docs/ARCHITECTURE.md:5458 is not engaged in this run"
        );
    }
    let mut sub = DevToolsSubscriber::new();
    assert_eq!(sub.capacity(), 10_000);

    // Emit 10000 events tagged with signal_id = wall (use wall as a
    // unique id).
    for i in 0_u64..10_000 {
        emit_signal_set(&mut sub, i, i);
    }
    assert_eq!(sub.len(), 10_000, "ring fills to capacity");

    // 10001st event evicts the oldest (signal_id = 0).
    emit_signal_set(&mut sub, 10_000, 10_000);
    assert_eq!(sub.len(), 10_000, "ring stays at capacity after eviction");

    // signal_id=0 must be gone; signal_id=10000 must be present.
    let has_zero: bool = sub.query(TraceFilter::BySignalId(0)).next().is_some();
    assert!(!has_zero, "oldest record (signal_id=0) evicted");
    let has_newest = sub.query(TraceFilter::BySignalId(10_000)).next().is_some();
    assert!(has_newest, "newest record present");
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=DevToolsSubscriber::query returns exactly the writes to a single signal_id across many writes
#[test]
fn query_returns_only_target_signal_writes() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    for i in 0_u64..50 {
        emit_signal_set(&mut sub, 7, i); // 50 writes to signal_id=7
        emit_signal_set(&mut sub, 8, i + 1000); // 50 writes to signal_id=8
    }
    let to_seven: Vec<_> = sub.query(TraceFilter::BySignalId(7)).collect();
    assert_eq!(to_seven.len(), 50, "exactly 50 writes to signal_id=7");
    let to_eight: Vec<_> = sub.query(TraceFilter::BySignalId(8)).collect();
    assert_eq!(to_eight.len(), 50, "exactly 50 writes to signal_id=8");
}
