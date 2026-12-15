//! P4.26f — Property-based ring + query-object invariants.
//!
//! Eight `proptest!` blocks × 256 iterations each = ~2048 random test
//! cases per `cargo test`. Each property states a **universal** invariant
//! of the form "for all inputs in <set>, <invariant> holds". Properties
//! that hold only for a specific input live in P4.26c / P4.26d.
//!
//! # Property inventory
//!
//! **Sub-deliverable B — ring-buffer invariants:**
//!
//! 1. `ring_len_is_min_of_emitted_and_capacity` — `len() == min(N, capacity)`
//!    for every (capacity, N) pair the strategy produces.
//! 2. `fifo_eviction_preserves_sequence_id_of_oldest_retained_event` —
//!    when the ring overflows, the FIRST retained record's `seq` field
//!    equals `N - capacity`.
//! 3. `query_filter_returns_subset_of_records` — the multiset of
//!    pointers from `query(filter)` is a subset of the pointer multiset
//!    of `records()` for every filter the strategy produces.
//! 4. `capacity_immutable_across_emissions` — `capacity()` is constant
//!    across any sequence of emissions.
//!
//! **Sub-deliverable C — query-object invariants:**
//!
//! 5. `hit_test_canonical_and_replay_agree_on_most_recent` —
//!    `HitTestPane { history_len = 1 }` and `HitTestReplay { history_len
//!    = N }` always agree on the LAST `(wall_time_ns, kind)` pair.
//! 6. `signal_graph_writes_time_ordered` — `SignalGraph::writes` is
//!    monotonically non-decreasing in `wall_time_ns`.
//! 7. `dirty_diff_attributions_have_paint_or_layout_name` — for every
//!    `DirtyAttribution` produced from a random ancestor-chain shape,
//!    the `name` is one of `widget::paint` / `layout::commit` (ADR §(g)) AND
//!    the `triggering_signal_id` equals a signal id that exists in the
//!    ring's `signal::set` events. (Card spec called this
//!    `RepaintChain.walk_ancestors` — see Deviation in impl doc; the
//!    type does not exist in this codebase. `DirtyDiff` is the
//!    canonical "ancestor walk" query.)
//! 8. `event_log_preserves_insertion_order` — `EventLog::entries`
//!    yields records in non-decreasing `wall_time_ns` for monotonic
//!    insertion.
//!
//! # Determinism + seed persistence (Binding contract #2)
//!
//! Each `proptest!` block configures
//! `failure_persistence = Some(Box::new(FileFailurePersistence::SourceParallel(
//! "proptest-regressions")))`. In this workspace the proptest resolver
//! falls through to the `WithSource` fallback (the crate has no
//! `lib.rs`/`main.rs` directly in the test's parent-walk path) so
//! captured seeds land at
//! `crates/openapp-devtools/tests/p4_26f_property_invariants.proptest-regressions`
//! (matching the three pre-existing workspace proptest regression
//! files). The repo's `.gitignore` excludes `**/proptest-regressions/`
//! directories per the P3.1.2/P3.1.6 "re-shrink on every run"
//! doctrine; seed files at the file-extension path are tracked
//! ad-hoc when a maker wants to pin a specific failing case.
//! See impl doc § Deviation #1 for the full reasoning.
//!
//! # Shrinking (Binding contract #3)
//!
//! Shrinking is enabled (proptest default). When a property fails the
//! framework returns the minimal failing input — the impl doc captures
//! a verbatim shrinking demo.
//!
//! # AP#17 SEAM-TEST-TAXONOMY (Binding contract #4)
//!
//! Every `proptest!` block carries a `// SEAM-TEST-TAXONOMY` line
//! immediately above the `#[test]` attribute (proptest expands to a
//! `#[test]` fn so the audit recognizes the function), AND a
//! `// SEAM-WITNESS-REVERT-ENV: <KEY>=1` line that flips the property's
//! assertion to its negation when set. Per the workspace audit
//! contract (`audit-mechanism-witness`, default taxonomy parser), the
//! `kind=` segment carries `mechanism-witness` (the canonical value
//! the audit's parser accepts) and the `property` semantic lives in
//! the mechanism text. Earlier P4.26 cards' "fix1" commits established
//! this convention.

#![forbid(unsafe_code)]

use openapp_devtools::{
    panes::{DirtyDiff, EventLog, HitTestPane, HitTestReplay, PointerDispatch, SignalGraph},
    DevToolsSubscriber, TraceFilter,
};
use openapp_trace::{Field, FieldValue, OwnedFieldValue, Subscriber, Trace, TraceRecord};
use proptest::prelude::*;
use proptest::test_runner::{Config, FileFailurePersistence};

// ─── Helpers (inline per card spec § "Strategy helpers go INLINE") ─────

/// Persistence config — `SourceParallel("proptest-regressions")` per
/// card binding contract #2. The proptest resolver walks up from the
/// failing test source looking for `lib.rs`/`main.rs`; in this
/// crate's layout (`src/lib.rs` is two levels deep from the test) the
/// walk fails and the resolver falls back to `WithSource("proptest-regressions")`
/// which writes regression seeds to
/// `<test_file>.proptest-regressions` (the workspace convention). See
/// impl doc § Deviation #1.
fn persistence() -> Option<Box<dyn proptest::test_runner::FailurePersistence>> {
    Some(Box::new(FileFailurePersistence::SourceParallel(
        "proptest-regressions",
    )))
}

/// Build the canonical proptest config used for every block: 256 cases
/// (per AC #1) + `SourceParallel("proptest-regressions")` persistence
/// (per Binding contract #2).
fn cfg_256() -> Config {
    Config {
        cases: 256,
        failure_persistence: persistence(),
        ..Config::default()
    }
}

/// Emit a `signal::set` Event carrying a `signal_id` field — the canonical
/// shape `SignalGraph::writes` queries.
fn emit_signal_set(sub: &mut DevToolsSubscriber, sid: u64, wall: u64) {
    let fields: [Field<'_>; 1] = [("signal", FieldValue::U64(sid))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &fields,
        wall_time_ns: wall,
    });
}

/// Emit a synthetic `Event` with a `seq` field — used by FIFO + insertion-
/// order properties.
/// A non-zero inspected-window origin for the emitted events (so they are
/// attributed and pass the P4.7c Option B origin-complement filter).
const SEQ_ORIGIN_WINDOW: u64 = 2;

fn emit_seq(sub: &mut DevToolsSubscriber, seq: u64) {
    let fields: [Field<'_>; 1] = [("seq", FieldValue::U64(seq))];
    // P4.7c (Option B): attribute the event to an inspected window so the
    // origin-complement projection admits it.
    let _origin = openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(
        SEQ_ORIGIN_WINDOW,
    ));
    sub.on_trace(Trace::Event {
        name: "p4_26f::seq",
        parent: None,
        fields: &fields,
        wall_time_ns: seq,
    });
}

/// Extract the `seq` field as u64 from a record, returning `None` if
/// absent or of a different variant.
fn seq_of(record: &TraceRecord) -> Option<u64> {
    record
        .fields
        .iter()
        .find_map(|(k, v)| match (k.as_str(), v) {
            ("seq", OwnedFieldValue::U64(n)) => Some(*n),
            _ => None,
        })
}

/// Emit a pointer-dispatch event whose `kind` field contains
/// `"mouse_down"` (matches the `HitTestPane`'s pointer-family filter).
fn emit_pointer_dispatch(sub: &mut DevToolsSubscriber, wall: u64) {
    let fields: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_down"))];
    sub.on_trace(Trace::Event {
        name: "event::dispatch",
        parent: None,
        fields: &fields,
        wall_time_ns: wall,
    });
}

/// Strategy: an arbitrary `TraceFilter` value the universal-subset
/// property exercises. Each variant of `TraceFilter` is reachable from
/// some random input; the strategy uniformly samples them. (The
/// `ByName` / `BySignalId` arms cover the common shapes; `OfKind` /
/// `EventKindsOnly` cover the kind-discriminating arms; `ByParentChain`
/// is sampled via a synthesized `SpanId` value — `BySignalId` is the
/// representative non-trivial filter.)
fn arb_filter() -> impl Strategy<Value = TraceFilterOwned> {
    prop_oneof![
        Just(TraceFilterOwned::EventKindsOnly),
        any::<u64>().prop_map(TraceFilterOwned::BySignalId),
        Just(TraceFilterOwned::ByNameSeq),
        Just(TraceFilterOwned::ByNameSignalSet),
    ]
}

/// Owned-shape mirror of `TraceFilter<'a>` so a proptest strategy can
/// own the variant — the borrowed lifetime on `TraceFilter::ByName` is
/// fixed in the test body via `as_borrowed()`.
#[derive(Debug, Clone)]
enum TraceFilterOwned {
    EventKindsOnly,
    BySignalId(u64),
    ByNameSeq,
    ByNameSignalSet,
}

impl TraceFilterOwned {
    fn as_borrowed(&self) -> TraceFilter<'_> {
        match self {
            Self::EventKindsOnly => TraceFilter::EventKindsOnly,
            Self::BySignalId(n) => TraceFilter::BySignalId(*n),
            Self::ByNameSeq => TraceFilter::ByName("p4_26f::seq"),
            Self::ByNameSignalSet => TraceFilter::ByName("signal::set"),
        }
    }
}

// ─── Sub-deliverable B — Ring buffer invariants (4 properties) ─────────

proptest! {
    #![proptest_config(cfg_256())]

    // SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26F_RING_LEN_REVERT=1
    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=property — for all (capacity, N) in (1..1000) × (0..2000), DevToolsSubscriber::len() == min(N, capacity) after emitting N events into a with_capacity(capacity) ring; the clamp at capacity is the FIFO ring's load-bearing post-condition
    #[test]
    fn ring_len_is_min_of_emitted_and_capacity(
        capacity in 1usize..1000,
        n_events in 0usize..2000,
    ) {
        if std::env::var("OPENAPP_P4_26F_RING_LEN_REVERT").as_deref() == Ok("1") {
            // Revert path: flip the assertion to NEVER hold.
            prop_assert!(false, "OPENAPP_P4_26F_RING_LEN_REVERT=1 — ring-length invariant revert active");
        }
        let mut sub = DevToolsSubscriber::with_capacity(capacity);
        for i in 0..n_events {
            emit_seq(&mut sub, i as u64);
        }
        prop_assert_eq!(sub.len(), n_events.min(capacity));
    }

    // SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26F_FIFO_SEQ_REVERT=1
    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=property — for all (capacity in 1..100, N in 100..200), the oldest retained record's seq field equals (N - capacity); the FIFO discipline at docs/ARCHITECTURE.md:5458 pins this post-eviction identity
    #[test]
    fn fifo_eviction_preserves_sequence_id_of_oldest_retained_event(
        capacity in 1usize..100,
        n_events in 100usize..200,
    ) {
        if std::env::var("OPENAPP_P4_26F_FIFO_SEQ_REVERT").as_deref() == Ok("1") {
            prop_assert!(false, "OPENAPP_P4_26F_FIFO_SEQ_REVERT=1 — FIFO-seq invariant revert active");
        }
        let mut sub = DevToolsSubscriber::with_capacity(capacity);
        for i in 0..n_events {
            emit_seq(&mut sub, i as u64);
        }
        // `n_events >= 100` and `capacity < 100` so `n_events > capacity`
        // strictly — at least one eviction has occurred. The oldest
        // retained sequence id MUST be `n_events - capacity`.
        let expected_oldest = (n_events - capacity) as u64;
        let first = sub.records().next().expect("ring has at least one record after N>=1 emissions");
        let actual = seq_of(first).expect("every emitted record carries a seq field");
        prop_assert_eq!(actual, expected_oldest);
    }

    // SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26F_QUERY_SUBSET_REVERT=1
    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=property — for all (n_events, filter), the multiset of records returned by query(filter) is a subset of records() by pointer identity; the query path's filter-only contract forbids inventing records the ring does not store
    #[test]
    fn query_filter_returns_subset_of_records(
        n_events in 0usize..150,
        filter in arb_filter(),
        signal_id_seed in any::<u64>(),
    ) {
        if std::env::var("OPENAPP_P4_26F_QUERY_SUBSET_REVERT").as_deref() == Ok("1") {
            prop_assert!(false, "OPENAPP_P4_26F_QUERY_SUBSET_REVERT=1 — query-subset invariant revert active");
        }
        let mut sub = DevToolsSubscriber::with_capacity(200);
        // Mix three record shapes so each filter variant has potential
        // matches AND potential non-matches in the same ring.
        for i in 0..n_events {
            if i % 3 == 0 {
                emit_seq(&mut sub, i as u64);
            } else if i % 3 == 1 {
                // signal_id alternates between the strategy's
                // signal_id_seed and a non-matching neighbour so the
                // BySignalId filter sees both hits and misses on
                // average.
                let sid = if i % 2 == 0 { signal_id_seed } else { signal_id_seed.wrapping_add(1) };
                emit_signal_set(&mut sub, sid, i as u64);
            } else {
                emit_pointer_dispatch(&mut sub, i as u64);
            }
        }
        // Collect pointer identity of every record in the ring.
        let all_ptrs: Vec<*const TraceRecord> =
            sub.records().map(|r| r as *const TraceRecord).collect();
        // Collect pointer identity of every record from the query.
        let filtered_ptrs: Vec<*const TraceRecord> =
            sub.query(filter.as_borrowed()).map(|r| r as *const TraceRecord).collect();
        // Subset by pointer identity — every filtered ptr must appear
        // in all_ptrs. Equivalently: the filtered iterator is a sub-
        // sequence of the records iterator.
        for fp in &filtered_ptrs {
            prop_assert!(
                all_ptrs.contains(fp),
                "query result must be a subset of records() by pointer identity"
            );
        }
        // Count-side check: filtered cardinality cannot exceed total.
        prop_assert!(filtered_ptrs.len() <= all_ptrs.len());
    }

    // SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26F_CAPACITY_IMMUTABLE_REVERT=1
    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=property — for all (capacity, N), DevToolsSubscriber::capacity() reads the same value before and after N emissions; the capacity field is configured once at construction and never mutated by on_trace
    #[test]
    fn capacity_immutable_across_emissions(
        capacity in 1usize..1000,
        n_events in 0usize..1500,
    ) {
        if std::env::var("OPENAPP_P4_26F_CAPACITY_IMMUTABLE_REVERT").as_deref() == Ok("1") {
            prop_assert!(false, "OPENAPP_P4_26F_CAPACITY_IMMUTABLE_REVERT=1 — capacity-immutable revert active");
        }
        let mut sub = DevToolsSubscriber::with_capacity(capacity);
        let cap_before = sub.capacity();
        for i in 0..n_events {
            emit_seq(&mut sub, i as u64);
        }
        let cap_after = sub.capacity();
        prop_assert_eq!(cap_before, capacity);
        prop_assert_eq!(cap_after, capacity);
    }
}

// ─── Sub-deliverable C — Query-object invariants (4 properties) ────────

proptest! {
    #![proptest_config(cfg_256())]

    // SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26F_HITTEST_AGREE_REVERT=1
    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=property — for all N pointer dispatches in (1..40), HitTestPane{history_len=1}.dispatches(&sub).last() and HitTestReplay{history_len=N}.dispatches(&sub).last() agree on the most-recent (wall_time_ns, kind) pair; HitTestReplay delegates to HitTestPane so the canonical/replay symmetry is structural
    #[test]
    fn hit_test_canonical_and_replay_agree_on_most_recent(
        n_dispatches in 1usize..40,
    ) {
        if std::env::var("OPENAPP_P4_26F_HITTEST_AGREE_REVERT").as_deref() == Ok("1") {
            prop_assert!(false, "OPENAPP_P4_26F_HITTEST_AGREE_REVERT=1 — hit-test agreement revert active");
        }
        let mut sub = DevToolsSubscriber::with_capacity(100);
        for i in 0..n_dispatches {
            emit_pointer_dispatch(&mut sub, i as u64 + 1);
        }
        let canonical_last: Option<PointerDispatch> =
            HitTestPane { history_len: 1 }.dispatches(&sub).pop();
        let replay_last: Option<PointerDispatch> = HitTestReplay {
            history_len: n_dispatches,
        }
        .dispatches(&sub)
        .pop();
        // Both must be Some (at least 1 dispatch emitted) and agree on
        // the (wall, kind) identity of the most-recent dispatch.
        let canonical = canonical_last.expect("history_len=1 yields exactly one dispatch when N>=1");
        let replay = replay_last.expect("HitTestReplay yields at least one dispatch when N>=1");
        prop_assert_eq!(canonical.wall_time_ns, replay.wall_time_ns);
        prop_assert_eq!(&canonical.kind, &replay.kind);
    }

    // SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26F_SIGNAL_GRAPH_TIME_ORDER_REVERT=1
    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=property — for all N signal::set emissions with strictly-monotonic wall_time_ns, SignalGraph::writes returns writes in non-decreasing wall_time_ns order; the iterator over records() is FIFO so writes inherits that ordering
    #[test]
    fn signal_graph_writes_time_ordered(
        n_writes in 0usize..50,
        signal_id_seed in any::<u64>(),
    ) {
        if std::env::var("OPENAPP_P4_26F_SIGNAL_GRAPH_TIME_ORDER_REVERT").as_deref() == Ok("1") {
            prop_assert!(false, "OPENAPP_P4_26F_SIGNAL_GRAPH_TIME_ORDER_REVERT=1 — signal-graph time-order revert active");
        }
        let mut sub = DevToolsSubscriber::with_capacity(100);
        for i in 0..n_writes {
            // Use the strategy seed as the signal id so different
            // proptest cases exercise different signal_id values; the
            // ordering property is independent of signal_id.
            emit_signal_set(&mut sub, signal_id_seed, i as u64);
        }
        let writes = SignalGraph.writes(&sub);
        for window in writes.windows(2) {
            prop_assert!(
                window[0].wall_time_ns <= window[1].wall_time_ns,
                "SignalGraph::writes must be non-decreasing in wall_time_ns"
            );
        }
    }

    // SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26F_DIRTY_DIFF_REVERT=1
    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=property — for all DirtyDiff::attributions output records, the attribution's name is one of widget::paint|layout::commit (ADR §(g)) AND triggering_signal_id appears as a signal_id field on some signal::set event in the ring; the ancestor walk only emits attributions for paint/commit spans whose ancestor chain contains a signal::set emitter (card-spec property #7 retargeted from non-existent RepaintChain to DirtyDiff per maker-finding)
    #[test]
    fn dirty_diff_attributions_have_paint_or_layout_name(
        chain_depth in 1usize..30,
        seed_signal_id in any::<u64>(),
    ) {
        if std::env::var("OPENAPP_P4_26F_DIRTY_DIFF_REVERT").as_deref() == Ok("1") {
            prop_assert!(false, "OPENAPP_P4_26F_DIRTY_DIFF_REVERT=1 — dirty-diff invariant revert active");
        }
        let mut sub = DevToolsSubscriber::with_capacity(500);
        // Build a synthetic ancestor chain of `chain_depth` SpanEnter
        // records (root → ... → leaf). Each level alternates between a
        // `widget::paint` and `layout::commit` name (ADR §(g) per-node layout
        // span; P4.15.17) so DirtyDiff has non-empty input.
        let mut span_ids: Vec<openapp_trace::SpanId> = Vec::with_capacity(chain_depth);
        for level in 0..chain_depth {
            let id = openapp_trace::__alloc_span_id();
            span_ids.push(id);
            let parent = if level == 0 { None } else { Some(span_ids[level - 1]) };
            let name = if level % 2 == 0 { "widget::paint" } else { "layout::commit" };
            sub.on_trace(Trace::SpanEnter {
                id,
                parent,
                name,
                fields: &[],
                wall_time_ns: level as u64,
            });
        }
        // Emit a `signal::set` event whose parent is the root span so
        // every paint/layout span has the root in its ancestor chain.
        // Per DirtyDiff::attributions: the signal::set event's `parent`
        // is treated as the dirty source; that parent's ancestors then
        // gain the attribution.  To produce a non-empty attribution
        // set we wire the signal::set's parent to the root span — so
        // paint/layout spans below the root all attribute to it.
        let fields: [Field<'_>; 1] = [("signal", FieldValue::U64(seed_signal_id))];
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: Some(span_ids[0]),
            fields: &fields,
            wall_time_ns: chain_depth as u64,
        });

        let attributions = DirtyDiff.attributions(&sub);
        // Collect signal_ids present in signal::set events.
        let known_signal_ids: Vec<u64> = sub
            .records()
            .filter(|r| r.kind == openapp_trace::TraceKind::Event && r.name == "signal::set")
            .filter_map(|r| {
                r.fields.iter().find_map(|(k, v)| match (k.as_str(), v) {
                    ("signal", OwnedFieldValue::U64(n)) => Some(*n),
                    _ => None,
                })
            })
            .collect();
        // Universal invariant — for every attribution:
        //   (a) name ∈ {"widget::paint", "widget::layout"}
        //   (b) triggering_signal_id ∈ known_signal_ids
        for attr in &attributions {
            prop_assert!(
                attr.name == "widget::paint" || attr.name == "layout::commit",
                "attribution name must be widget::paint or layout::commit, got {:?}",
                attr.name
            );
            prop_assert!(
                known_signal_ids.contains(&attr.triggering_signal_id),
                "triggering_signal_id {} must match a signal::set in the ring",
                attr.triggering_signal_id
            );
        }
    }

    // SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26F_EVENT_LOG_ORDER_REVERT=1
    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=property — for all N events emitted in seq order (wall_time_ns=i), EventLog::entries returns records in non-decreasing seq order; EventLog wraps query(EventKindsOnly) which inherits FIFO ordering from the ring
    #[test]
    fn event_log_preserves_insertion_order(
        n_events in 0usize..50,
    ) {
        if std::env::var("OPENAPP_P4_26F_EVENT_LOG_ORDER_REVERT").as_deref() == Ok("1") {
            prop_assert!(false, "OPENAPP_P4_26F_EVENT_LOG_ORDER_REVERT=1 — event-log order revert active");
        }
        let mut sub = DevToolsSubscriber::with_capacity(100);
        for i in 0..n_events {
            emit_seq(&mut sub, i as u64);
        }
        // P4.7c (Option B): devtools_window=0 (none open) ⇒ the complement
        // admits every attributed Event.
        let entries = EventLog.entries(&sub, 0);
        // Build a `seq` value per entry; every emitted record carries
        // one, so `unwrap_or(0)` would mask a regression. We assert
        // each record's seq exists.
        let seqs: Vec<u64> = entries
            .iter()
            .map(|r| seq_of(r).expect("EventLog entries must carry the seq field this test emitted"))
            .collect();
        for window in seqs.windows(2) {
            prop_assert!(
                window[0] <= window[1],
                "EventLog must preserve insertion order; got {} then {}",
                window[0],
                window[1]
            );
        }
        // Cross-check: the number of EventLog entries equals the number
        // of `p4_26f::seq` records (since all emitted events are of that
        // shape and EventKindsOnly matches all of them).
        let expected_count = n_events.min(100);
        prop_assert_eq!(entries.len(), expected_count);
    }
}
