//! P4.26c Sub-deliverable B — FIFO eviction ordering.
//!
//! Pins three eviction behaviors with sequence-number-tagged synthetic
//! events so each test asserts WHICH events are present, not just the
//! count:
//!
//! 1. `eviction_drops_oldest_first` — 10001 events into a 10000-cap
//!    ring; event #0 evicted, event #10000 present.
//! 2. `multiple_eviction_cycles` — five 10000-event cycles into a
//!    10000-cap ring; only the final cycle's events remain.
//! 3. `boundary_at_exact_capacity` — push exactly 10000 then one more;
//!    oldest is now event #1 (event #0 evicted).
//!
//! Every assertion is on observable outputs (`records()` iteration,
//! `len()`). No private-field access — a maker swapping the
//! `VecDeque<TraceRecord>` for a head-indexed `Vec<TraceRecord>` does
//! not need to edit these tests.

use openapp_devtools::{DevToolsSubscriber, TraceFilter};
use openapp_trace::{Field, FieldValue, OwnedFieldValue, Subscriber, Trace};

fn emit_seq(sub: &mut DevToolsSubscriber, seq: u64) {
    let fields: [Field<'_>; 1] = [("seq", FieldValue::U64(seq))];
    sub.on_trace(Trace::Event {
        name: "test::seq",
        parent: None,
        fields: &fields,
        wall_time_ns: seq,
    });
}

fn seq_of(record: &openapp_trace::TraceRecord) -> Option<u64> {
    record.fields.iter().find_map(|(k, v)| {
        if k == "seq" {
            if let OwnedFieldValue::U64(n) = v {
                Some(*n)
            } else {
                None
            }
        } else {
            None
        }
    })
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_FIFO_OLDEST_FIRST_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber drops the oldest record (seq=0) when a 10001st event arrives into a 10000-cap ring; the FIFO discipline at docs/ARCHITECTURE.md:5458 rejects drop-newest and LRU
#[test]
fn eviction_drops_oldest_first() {
    if std::env::var("OPENAPP_P4_26C_FIFO_OLDEST_FIRST_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26C_FIFO_OLDEST_FIRST_REVERT=1 — oldest-first eviction revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(10_000);
    // Emit 10001 events tagged seq=0..=10000.
    for i in 0_u64..=10_000 {
        emit_seq(&mut sub, i);
    }
    assert_eq!(sub.len(), 10_000, "ring stays clamped at capacity 10000");
    // The oldest (seq=0) MUST be gone; the newest (seq=10000) MUST be present.
    let seqs: Vec<u64> = sub.records().filter_map(seq_of).collect();
    assert_eq!(seqs.len(), 10_000, "all retained records carry a seq field");
    assert_eq!(
        seqs.first().copied(),
        Some(1),
        "oldest retained record is seq=1 (seq=0 evicted)"
    );
    assert_eq!(
        seqs.last().copied(),
        Some(10_000),
        "newest record is seq=10000"
    );
    // Cross-check via the query path: seq=0 must NOT appear anywhere.
    // Use ByName for the existence check; the seq=0 record had wall_time_ns=0.
    let has_seq_zero = sub
        .query(TraceFilter::ByName("test::seq"))
        .any(|r| seq_of(r) == Some(0));
    assert!(
        !has_seq_zero,
        "seq=0 is fully removed (no query path retrieves it)"
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_FIFO_MULTI_CYCLE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber maintains the FIFO ordering across five 10000-event cycles (5×10000 = 50000 pushes into a 10000-cap ring); only the final cycle's events (seq 40000..=49999) remain
#[test]
fn multiple_eviction_cycles() {
    if std::env::var("OPENAPP_P4_26C_FIFO_MULTI_CYCLE_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26C_FIFO_MULTI_CYCLE_REVERT=1 — multi-cycle FIFO revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(10_000);
    // Push 50000 events tagged seq=0..50000 (five full cycles).
    for i in 0_u64..50_000 {
        emit_seq(&mut sub, i);
    }
    assert_eq!(sub.len(), 10_000, "ring clamped at 10000 across all cycles");
    let seqs: Vec<u64> = sub.records().filter_map(seq_of).collect();
    assert_eq!(
        seqs.len(),
        10_000,
        "all 10000 retained records carry seq fields"
    );
    assert_eq!(
        seqs.first().copied(),
        Some(40_000),
        "oldest retained is seq=40000 (start of final cycle)"
    );
    assert_eq!(
        seqs.last().copied(),
        Some(49_999),
        "newest retained is seq=49999 (end of final cycle)"
    );
    // Pin: every retained seq is in the final-cycle range [40000, 49999].
    for s in &seqs {
        assert!(
            (40_000..50_000).contains(s),
            "retained seq {s} must be in the final-cycle range [40000, 50000)"
        );
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_FIFO_EXACT_BOUNDARY_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber at exact capacity (push 10000th record) holds 10000 with seq=0 still present; the 10001st push evicts exactly seq=0 and the new oldest is seq=1
#[test]
fn boundary_at_exact_capacity() {
    if std::env::var("OPENAPP_P4_26C_FIFO_EXACT_BOUNDARY_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26C_FIFO_EXACT_BOUNDARY_REVERT=1 — exact-boundary revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(10_000);
    // Push exactly 10000 events; ring is now full but no eviction yet.
    for i in 0_u64..10_000 {
        emit_seq(&mut sub, i);
    }
    assert_eq!(sub.len(), 10_000, "ring at exact capacity");
    let seqs_before: Vec<u64> = sub.records().filter_map(seq_of).collect();
    assert_eq!(
        seqs_before.first().copied(),
        Some(0),
        "before-eviction: oldest is seq=0"
    );
    assert_eq!(
        seqs_before.last().copied(),
        Some(9_999),
        "before-eviction: newest is seq=9999"
    );

    // Now push one more — the 10001st event. seq=0 MUST be evicted; the
    // new oldest MUST be seq=1.
    emit_seq(&mut sub, 10_000);
    assert_eq!(
        sub.len(),
        10_000,
        "ring still at capacity after boundary push"
    );
    let seqs_after: Vec<u64> = sub.records().filter_map(seq_of).collect();
    assert_eq!(
        seqs_after.first().copied(),
        Some(1),
        "after-eviction: oldest is now seq=1"
    );
    assert_eq!(
        seqs_after.last().copied(),
        Some(10_000),
        "after-eviction: newest is seq=10000"
    );
    // Sanity: seq=0 is gone, seq=10000 is present.
    assert!(
        !seqs_after.contains(&0),
        "seq=0 fully evicted on the exact-boundary push"
    );
}
