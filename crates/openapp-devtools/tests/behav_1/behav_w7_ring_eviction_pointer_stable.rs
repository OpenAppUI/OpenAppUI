//! Audit W7 / A5-14 — the DevTools trace ring evicts the oldest record in
//! **O(1)** (a head-index advance into the `Cell<Vec<TraceRecord>>`), not O(n)
//! (`Vec::remove(0)`).
//!
//! ── Why a pointer-stability witness (not a FIFO-content proptest) ──────────
//!
//! FIFO *content* correctness (oldest-first, clamped at capacity) is preserved
//! by BOTH `Vec::remove(0)` and the head-index scheme, so the existing
//! `p4_1::p4_26c_subscriber_fifo_eviction` tests are GREEN on either impl and
//! cannot RED the perf regression. The ONLY observable difference between the
//! two evictions is COST: `Vec::remove(0)` memmoves every surviving element one
//! slot down on every trace once the ring is full (O(n)); advancing the head
//! index leaves the survivors' slots untouched (O(1) until the amortized drain).
//!
//! A move is observable band-aid-immune WITHOUT a wall-clock: after an
//! over-capacity push, a survivor record's ADDRESS is unchanged under the O(1)
//! head-advance but SHIFTED (its slot moved down) under the O(n) memmove. This
//! test captures a middle survivor's address before and after the eviction and
//! pins that it does not move — a direct witness of the O(1) property. (A single
//! over-capacity push never triggers the prefix-drain compaction, which only
//! fires once the dead prefix reaches `capacity`, so survivors stay put here.)
//!
//! RED on the pre-fix tree (`Cell<Vec<TraceRecord>>` + `Vec::remove(0)`): the
//! survivor is relocated one slot down, so the two addresses differ.
//! GREEN post-fix (`Cell<Vec<TraceRecord>>` + head-index advance): identical.
//!
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the address-equality
//! assertion. Run named:
//! `cargo nextest run -p openapp-devtools --features devtools \
//!    -E 'test(behav_w7_ring_eviction_pointer_stable::)'`

use openapp_trace::{Field, FieldValue, OwnedFieldValue, Subscriber, Trace, TraceRecord};

use openapp_devtools::DevToolsSubscriber;

/// Emit one `test::seq` Event tagged `seq=n` into `sub`.
fn emit_seq(sub: &mut DevToolsSubscriber, seq: u64) {
    let fields: [Field<'_>; 1] = [("seq", FieldValue::U64(seq))];
    sub.on_trace(Trace::Event {
        name: "test::seq",
        parent: None,
        fields: &fields,
        wall_time_ns: seq,
    });
}

fn seq_of(record: &TraceRecord) -> Option<u64> {
    record
        .fields
        .iter()
        .find_map(|(k, v)| match (k.as_str(), v) {
            ("seq", OwnedFieldValue::U64(n)) => Some(*n),
            _ => None,
        })
}

/// The physical address of the ring record carrying `seq == target`, or `None`
/// if it is not present. Returned as a `usize` so no borrow of `sub` is held
/// across the subsequent mutation.
fn addr_of_seq(sub: &DevToolsSubscriber, target: u64) -> Option<usize> {
    sub.records()
        .find(|r| seq_of(r) == Some(target))
        .map(|r| r as *const TraceRecord as usize)
}

/// A record that SURVIVES an over-capacity eviction must not be relocated: the
/// O(1) head-index advance leaves the survivor's slot fixed, whereas
/// `Vec::remove(0)` (O(n)) memmoves every survivor one slot down. We pin the
/// survivor's ADDRESS across the eviction.
#[test]
fn surviving_record_is_not_relocated_by_eviction() {
    // A small ring so the whole test is cheap; the eviction discipline is
    // capacity-independent.
    const CAP: u64 = 8;
    let mut sub = DevToolsSubscriber::with_capacity(CAP as usize);

    // Fill the ring exactly: seq = 0..CAP.
    for i in 0..CAP {
        emit_seq(&mut sub, i);
    }
    assert_eq!(sub.len(), CAP as usize, "ring is full at capacity");

    // Capture the address of a MIDDLE survivor (seq=3). It will survive the
    // next push (only seq=0 is evicted).
    let before = addr_of_seq(&sub, 3).expect("seq=3 present before eviction");

    // One more push → the ring is at capacity, so the OLDEST (seq=0) is
    // evicted and seq=CAP is appended. seq=3 survives.
    emit_seq(&mut sub, CAP);
    assert_eq!(sub.len(), CAP as usize, "ring still clamped at capacity");

    // Correctness cross-check (holds on BOTH impls; documents FIFO):
    assert!(
        seq_of(sub.records().next().expect("non-empty")) == Some(1),
        "oldest surviving record is seq=1 (seq=0 evicted)"
    );
    assert!(
        !sub.records().any(|r| seq_of(r) == Some(0)),
        "seq=0 is fully evicted"
    );

    // The load-bearing O(1) witness: seq=3 was NOT relocated by the eviction.
    let after = addr_of_seq(&sub, 3).expect("seq=3 still present after eviction");
    assert_eq!(
        before, after,
        "surviving record seq=3 must keep its slot address across the eviction — \
         O(1) `VecDeque::pop_front` advances the head and never moves survivors; \
         the pre-fix O(n) `Vec::remove(0)` memmoved every survivor one slot down \
         on this push (A5-14)"
    );
}
