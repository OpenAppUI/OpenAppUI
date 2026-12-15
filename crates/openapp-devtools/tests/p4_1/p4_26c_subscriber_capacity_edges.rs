//! P4.26c Sub-deliverable A — `DevToolsSubscriber` capacity edge cases.
//!
//! Pins four boundary behaviors:
//! 1. `with_capacity(0)` panics with the descriptive message claimed by
//!    the production rustdoc (`subscriber.rs:80-85`).
//! 2. `with_capacity(1)` evicts the only record after the second push
//!    — capacity-1 is a valid edge, not a degenerate panic.
//! 3. `with_capacity(10_000)` (canonical) holds EXACTLY 10000 records
//!    after 10000 pushes — fills the ring to capacity without eviction.
//! 4. `with_capacity(100_000)` (stress) accepts 100000 events without
//!    OOM or panic — soak witness that capacity is honored beyond the
//!    canonical 10000.
//!
//! Each test is a regression backstop pinning observable behavior
//! (`len()`, `capacity()`, `records()` content) — no private-field
//! access; refactoring the ring to e.g. `Vec<TraceRecord>` + head index
//! does not require editing these tests.

use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

fn emit(sub: &mut DevToolsSubscriber, wall: u64) {
    let fields: [Field<'_>; 1] = [("seq", FieldValue::U64(wall))];
    sub.on_trace(Trace::Event {
        name: "test::event",
        parent: None,
        fields: &fields,
        wall_time_ns: wall,
    });
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_CAPACITY_ZERO_PANIC_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber::with_capacity(0) panics with descriptive message "capacity must be > 0" per the no-unwrap_or_default framework-quality-value-4
#[test]
#[should_panic(expected = "capacity must be > 0")]
fn capacity_zero_panics() {
    if std::env::var("OPENAPP_P4_26C_CAPACITY_ZERO_PANIC_REVERT").as_deref() == Ok("1") {
        // Synthetic revert: short-circuit the constructor call so the
        // #[should_panic] expectation is NOT satisfied. The audit step
        // expects this to surface as a baseline-pass / revert-fail pair.
        return;
    }
    let _ = DevToolsSubscriber::with_capacity(0);
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_CAPACITY_ONE_EVICTION_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber::with_capacity(1) holds exactly one record after one push and evicts it on the second push (the FIFO discipline applies at every non-zero capacity)
#[test]
fn capacity_one_evicts_after_two_events() {
    if std::env::var("OPENAPP_P4_26C_CAPACITY_ONE_EVICTION_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_CAPACITY_ONE_EVICTION_REVERT=1 — capacity-1 eviction revert \
             active; the FIFO discipline at docs/ARCHITECTURE.md:5458 is not engaged"
        );
    }
    let mut sub = DevToolsSubscriber::with_capacity(1);
    assert_eq!(sub.capacity(), 1, "capacity exposed as constructed");
    assert!(sub.is_empty(), "fresh ring is empty");
    emit(&mut sub, 100);
    assert_eq!(sub.len(), 1, "first push lands");
    let first_walls: Vec<u64> = sub.records().map(|r| r.wall_time_ns).collect();
    assert_eq!(first_walls, vec![100], "single record is the first emit");
    emit(&mut sub, 200);
    assert_eq!(
        sub.len(),
        1,
        "second push stays at capacity 1 (FIFO eviction)"
    );
    let second_walls: Vec<u64> = sub.records().map(|r| r.wall_time_ns).collect();
    assert_eq!(
        second_walls,
        vec![200],
        "FIFO: oldest (wall=100) evicted, newest (wall=200) retained"
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_CAPACITY_10000_CANONICAL_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber::with_capacity(10_000) accepts exactly 10000 pushes without eviction and exposes capacity == 10_000 (ARCH §15.4 canonical)
#[test]
fn capacity_canonical_10000_holds_exactly_10000() {
    if std::env::var("OPENAPP_P4_26C_CAPACITY_10000_CANONICAL_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_CAPACITY_10000_CANONICAL_REVERT=1 — canonical capacity revert \
             active; ARCH §15.4 capacity=10000 not engaged in this run"
        );
    }
    let mut sub = DevToolsSubscriber::with_capacity(10_000);
    assert_eq!(
        sub.capacity(),
        DevToolsSubscriber::DEFAULT_CAPACITY,
        "with_capacity(10_000) matches the DEFAULT_CAPACITY constant"
    );
    for i in 0_u64..10_000 {
        emit(&mut sub, i);
    }
    assert_eq!(sub.len(), 10_000, "ring fills to exactly 10000 records");
    assert_eq!(sub.capacity(), 10_000, "capacity unchanged by pushes");
    // First emit + last emit both still present (no eviction yet).
    let walls: Vec<u64> = sub.records().map(|r| r.wall_time_ns).collect();
    assert_eq!(
        walls.first().copied(),
        Some(0),
        "oldest still present (wall=0)"
    );
    assert_eq!(walls.last().copied(), Some(9_999), "newest is wall=9_999");
    assert_eq!(
        walls.len(),
        10_000,
        "records iterator yields exactly 10000 entries"
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_CAPACITY_STRESS_100K_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=flake-tolerated; mechanism=DevToolsSubscriber::with_capacity(100_000) accepts 100000 events without OOM or panic — soak witness for the dynamic-capacity contract beyond ARCH §15.4 canonical; flake-tolerated=load:100000-events
#[test]
fn capacity_stress_100k_does_not_oom_or_panic() {
    if std::env::var("OPENAPP_P4_26C_CAPACITY_STRESS_100K_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_CAPACITY_STRESS_100K_REVERT=1 — 100k stress revert active; \
             dynamic-capacity contract not engaged in this run"
        );
    }
    let mut sub = DevToolsSubscriber::with_capacity(100_000);
    for i in 0_u64..100_000 {
        emit(&mut sub, i);
    }
    assert_eq!(sub.len(), 100_000, "ring fills to 100k without eviction");
    assert_eq!(sub.capacity(), 100_000, "stress capacity honored");
}
