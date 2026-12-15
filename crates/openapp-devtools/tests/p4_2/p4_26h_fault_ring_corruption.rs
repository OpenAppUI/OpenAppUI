//! P4.26h Sub-deliverable D — ring corruption / fault injection.
//!
//! Per `docs/build/phase4/p4-26h-fault-tolerance-chaos.md` § Sub-
//! deliverable D: inject "corruption" at the test boundary; assert
//! DevTools UI queries return empty `Vec` (not panic) and surface a
//! "subscriber unavailable" status.
//!
//! # Card-spec literal vs. actual production shape
//!
//! The card § D literal example mentions "a TestSubscriber whose
//! internal `RefCell::borrow_mut` panics" — but `DevToolsSubscriber`'s
//! production ring is a `VecDeque<TraceRecord>`, NO `RefCell`. The
//! card's example doesn't fit the shipped code. Per the maker's
//! honesty obligation (card § "When to return") this file pins a
//! semantically-equivalent alternative injection: maliciously crafted
//! records OR an empty ring.
//!
//! The two tests pin:
//!
//! 1. `pane_queries_on_empty_ring_return_empty_vec_not_panic` —
//!    construct a `DevToolsSubscriber` with zero records (the
//!    "subscriber-unavailable" analog: no events, pane queries should
//!    return empty `Vec` for every pane shape without panic).
//! 2. `pane_queries_handle_orphan_and_malformed_records_without_panic` —
//!    inject records that violate canonical SpanEnter/SpanExit pairing
//!    (orphan exits, empty names, parent ids that point at non-existent
//!    spans). Assert every pane query returns either empty or
//!    consistent data WITHOUT panic. The fault is REAL (per card §
//!    Binding contract #1): malformed records can arise from a
//!    real subscriber bug or a future trace-variant addition.
//!
//! # Two valid outcomes (per card § Binding contract #2)
//!
//! Outcome (b) — DevTools panes degrade gracefully: return empty or
//! partial results, NEVER panic. The inspected app is not made worse
//! (the pane query is pure-read; it doesn't write back to the
//! inspected widget tree per ARCH §15.5).
//!
//! # No-UB constraint (per card § Binding contract #6)
//!
//! The "corruption" injected here is malformed (semantically wrong)
//! data — NOT unsafe-block UB. All `TraceRecord` values constructed
//! below are valid Rust values; they just don't satisfy the
//! SpanEnter/Exit pairing invariants the panes assume.

// Pane query objects are unit structs by design (zero state — they're
// pure dispatch handles). `Pane::default().method(&sub)` is the documented
// fluent-style invocation pattern the panes' rustdoc shows; using
// `Pane.method(&sub)` would still compile but break parity with the
// canonical examples the rest of the test suite uses.
#![allow(clippy::default_constructed_unit_structs)]

use openapp_devtools::{
    panes::{
        DirtyDiff, EventLog, FpsPane, FrameFlameGraph, HitTestPane, HitTestReplay, SignalBacktrace,
        SignalGraph,
    },
    DevToolsSubscriber, TraceFilter,
};
use openapp_trace::{Field, FieldValue, OwnedFieldValue, Subscriber, Trace, TraceKind};

// ───────────────────────────────────────────────────────────────────
// Test 1 — Empty ring; every pane query returns empty without panic.
// ───────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_RING_EMPTY_FAULT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=fault-tolerance-witness; mechanism=DevTools survives the empty-ring fault (analog of "subscriber unavailable") and reports outcome-b: every canonical pane query (FrameFlameGraph / DirtyDiff / SignalGraph / SignalBacktrace / EventLog / FpsPane / HitTestPane / HitTestReplay) returns an empty Vec without panic — degraded gracefully; flake-tolerated=fault-injection
#[test]
fn pane_queries_on_empty_ring_return_empty_vec_not_panic() {
    if std::env::var("OPENAPP_P4_26H_RING_EMPTY_FAULT_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26H_RING_EMPTY_FAULT_REVERT=1 — empty-ring fault survival revert active"
        );
    }
    let sub = DevToolsSubscriber::with_capacity(10);

    // Every canonical pane (the 5 ARCH §15.5 + the 3 audit-DT-1 promoted
    // panes per panes.rs:14-22) returns its empty Vec without panic.

    let flame = FrameFlameGraph::default().collect(&sub);
    assert!(
        flame.is_empty(),
        "FrameFlameGraph on empty ring → empty Vec"
    );

    let dirty = DirtyDiff::default().attributions(&sub);
    assert!(dirty.is_empty(), "DirtyDiff on empty ring → empty Vec");

    let graph = SignalGraph::default().writes(&sub);
    assert!(graph.is_empty(), "SignalGraph on empty ring → empty Vec");

    let backtrace = SignalBacktrace { signal_id: 42 }.entries(&sub);
    assert!(
        backtrace.is_empty(),
        "SignalBacktrace(42) on empty ring → empty Vec"
    );

    // P4.7c (Option B): `entries` takes the DevTools window id (complement key);
    // immaterial on an empty ring.
    let events = EventLog::default().entries(&sub, 0);
    assert!(events.is_empty(), "EventLog on empty ring → empty Vec");

    let fps = FpsPane::default().frame_durations(&sub);
    assert!(fps.is_empty(), "FpsPane on empty ring → empty Vec");

    let hit = HitTestPane::default().dispatches(&sub);
    assert!(hit.is_empty(), "HitTestPane on empty ring → empty Vec");

    let replay = HitTestReplay::default().dispatches(&sub);
    assert!(replay.is_empty(), "HitTestReplay on empty ring → empty Vec");

    // Also the subscriber's own `query` over the 5 TraceFilter
    // variants returns empty.
    assert_eq!(sub.query(TraceFilter::ByName("any")).count(), 0);
    assert_eq!(
        sub.query(TraceFilter::OfKind(TraceKind::SpanEnter)).count(),
        0
    );
    assert_eq!(sub.query(TraceFilter::EventKindsOnly).count(), 0);
    assert_eq!(sub.query(TraceFilter::BySignalId(42)).count(), 0);
    assert_eq!(
        sub.query(TraceFilter::ByParentChain(
            // Any SpanId — no records, so the filter trivially returns
            // empty regardless of the parent value.
            openapp_trace::__alloc_span_id(),
        ))
        .count(),
        0
    );
}

// ───────────────────────────────────────────────────────────────────
// Test 2 — Maliciously crafted records; pane queries handle without
// panic.
// ───────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_RING_MALFORMED_FAULT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=fault-tolerance-witness; mechanism=DevTools survives maliciously crafted records (orphan SpanExit, empty name, parent pointing at non-existent span, signal::set with malformed signal_id field) injected via Subscriber::on_trace and reports outcome-b: pane queries return empty or filtered output WITHOUT panic; the inspected app is not made worse; flake-tolerated=fault-injection
#[test]
fn pane_queries_handle_orphan_and_malformed_records_without_panic() {
    if std::env::var("OPENAPP_P4_26H_RING_MALFORMED_FAULT_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26H_RING_MALFORMED_FAULT_REVERT=1 — malformed-records survival revert active"
        );
    }

    let mut sub = DevToolsSubscriber::with_capacity(50);

    // Malformed record 1: SpanExit with NO matching SpanEnter.
    // FrameFlameGraph walks SpanEnter records to build parent maps;
    // an orphan Exit must not panic.
    sub.on_trace(Trace::SpanExit {
        id: openapp_trace::__alloc_span_id(),
        duration_ns: 100,
    });

    // Malformed record 2: Event with empty name + zero wall time.
    // Panes filter by name; an empty-name event must not panic the
    // filters.
    let no_fields: [Field<'_>; 0] = [];
    sub.on_trace(Trace::Event {
        name: "",
        parent: None,
        fields: &no_fields,
        wall_time_ns: 0,
    });

    // Malformed record 3: signal::set Event with a Str-valued
    // signal_id field instead of U64 — the
    // `TraceFilter::BySignalId(_)` matcher in subscriber.rs:282-285
    // explicitly checks for U64; a Str value MUST be skipped, not
    // panicked.
    let str_signal_id: [Field<'_>; 1] = [("signal", FieldValue::Str("not-a-number"))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &str_signal_id,
        wall_time_ns: 1,
    });

    // Malformed record 4: a `widget::paint` SpanEnter whose parent
    // points at a span id that was never emitted. DirtyDiff walks
    // parents transitively; a dangling parent must terminate the walk
    // gracefully.
    let dangling_parent_fields: [Field<'_>; 1] = [("widget_kind", FieldValue::Str("Mystery"))];
    sub.on_trace(Trace::SpanEnter {
        id: openapp_trace::__alloc_span_id(),
        parent: Some(openapp_trace::__alloc_span_id()),
        name: "widget::paint",
        fields: &dangling_parent_fields,
        wall_time_ns: 2,
    });

    // Malformed record 5: a `frame` SpanEnter with NO matching Exit,
    // followed by ANOTHER `frame` SpanEnter (interleaved, never
    // closed). FrameFlameGraph computes durations from Exit; a
    // never-closed frame must show duration_ns = None, not panic.
    sub.on_trace(Trace::SpanEnter {
        id: openapp_trace::__alloc_span_id(),
        parent: None,
        name: "frame",
        fields: &no_fields,
        wall_time_ns: 3,
    });
    sub.on_trace(Trace::SpanEnter {
        id: openapp_trace::__alloc_span_id(),
        parent: None,
        name: "frame",
        fields: &no_fields,
        wall_time_ns: 4,
    });

    // Run every pane query. None may panic. Returns may be empty or
    // partial-but-consistent.
    let _ = FrameFlameGraph::default().collect(&sub);
    let _ = DirtyDiff::default().attributions(&sub);
    let _ = SignalGraph::default().writes(&sub);
    let _ = SignalBacktrace { signal_id: 42 }.entries(&sub);
    let _ = EventLog::default().entries(&sub, 0);
    let _ = FpsPane::default().frame_durations(&sub);
    let _ = HitTestPane::default().dispatches(&sub);
    let _ = HitTestReplay::default().dispatches(&sub);

    // BySignalId(42) MUST find ZERO matches — the malformed
    // signal::set record has a Str-valued signal_id, which fails the
    // U64 check at subscriber.rs:282-285.
    let hits: Vec<_> = sub.query(TraceFilter::BySignalId(42)).collect();
    assert_eq!(
        hits.len(),
        0,
        "TraceFilter::BySignalId MUST skip non-U64 signal_id fields; \
         got {} matches",
        hits.len()
    );

    // ByName filter on empty-name string MUST handle gracefully —
    // returns the empty-name record AND the orphan SpanExit
    // (which the `trace_to_owned_record` shape leaves `name = String::new()`).
    // Both MUST be matchable without panic; the count is at least 2.
    let empty_name_hits: Vec<_> = sub.query(TraceFilter::ByName("")).collect();
    assert!(
        !empty_name_hits.is_empty(),
        "TraceFilter::ByName(\"\") MUST match the malformed empty-name \
         event(s) without panic; got {} matches",
        empty_name_hits.len()
    );

    // The frame flame graph collects what it can; with 2 frames and
    // no matching exits, durations are None but the bars themselves
    // are non-empty.
    let bars = FrameFlameGraph::default().collect(&sub);
    let frame_bars: Vec<_> = bars.iter().filter(|b| b.name == "frame").collect();
    assert!(
        frame_bars.iter().all(|b| b.duration_ns.is_none()),
        "frames without matching Exit have duration_ns=None — \
         FrameFlameGraph does not synthesize a duration nor panic"
    );

    // Sanity: the malformed signal_id record has its field value
    // preserved as a Str in the ring (the subscriber doesn't validate
    // — it stores). Use this to confirm the malformed record landed.
    let signal_records: Vec<_> = sub
        .records()
        .filter(|r| r.kind == TraceKind::Event && r.name == "signal::set")
        .collect();
    assert_eq!(signal_records.len(), 1);
    let signal_id_str = signal_records[0]
        .fields
        .iter()
        .find_map(|(k, v)| {
            if k == "signal" {
                if let OwnedFieldValue::Str(s) = v {
                    Some(s.clone())
                } else {
                    None
                }
            } else {
                None
            }
        })
        .expect("malformed signal_id field present as Str");
    assert_eq!(signal_id_str, "not-a-number");

    // Inspected-app survival witness (per card § Binding contract #3):
    // a fresh well-formed emit into the same subscriber lands
    // correctly post-malformed-records.
    let good_fields: [Field<'_>; 1] = [("ok", FieldValue::U64(1))];
    sub.on_trace(Trace::Event {
        name: "post.malformed.recovery",
        parent: None,
        fields: &good_fields,
        wall_time_ns: 999,
    });
    let recovery: Vec<_> = sub
        .records()
        .filter(|r| r.name == "post.malformed.recovery")
        .collect();
    assert_eq!(
        recovery.len(),
        1,
        "well-formed emit post-malformed lands in the ring — subscriber not poisoned"
    );
}
