//! P4.26d Sub-deliverable E — `DirtyDiff` exhaustive data-correctness.
//!
//! Field-precise assertions on every `DirtyDiff::attributions(&sub)`
//! return value. Pins:
//! 1. One attribution per (paint span, ancestor signal::set) pair —
//!    multi-write coalesces to N rows where N = distinct ancestor
//!    signal::set emissions.
//! 2. `layout::commit` (ADR §(g) per-node layout span) symmetric with
//!    `widget::paint` (both names surfaced).
//! 3. The `by_widget` pivot — group attributions by paint span id.
//! 4. The `by_signal` pivot — group attributions by triggering signal id.
//!
//! The "pivot" views are constructed locally over the canonical
//! attributions vector — DirtyDiff exposes a single shape and the
//! pivot is consumer-side composition per P4.16's PLAN §8.5 #54
//! contract (`crates/openapp-devtools/src/inner/panes.rs:404-407`).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use openapp_devtools::panes::{DirtyAttribution, DirtyDiff};
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, SpanId, Subscriber, Trace};

fn alloc_id() -> SpanId {
    openapp_trace::__alloc_span_id()
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_DIRTY_PER_SIGNAL_PER_PAINT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DirtyDiff::attributions emits one row per (paint span × ancestor signal::set) pair — 3 distinct signal::set ancestors over 1 paint yield 3 attribution rows
#[test]
fn emits_one_attribution_per_signal_per_paint() {
    if std::env::var("OPENAPP_P4_26D_DIRTY_PER_SIGNAL_PER_PAINT_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_DIRTY_PER_SIGNAL_PER_PAINT_REVERT=1 — dirty per-signal-per-paint revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    // handler {
    //   signal::set(1)
    //   signal::set(2)
    //   signal::set(3)
    // }
    // widget::paint (parent = handler)
    let handler = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: handler,
        parent: None,
        name: "event::handler",
        fields: &[],
        wall_time_ns: 100,
    });
    let sf1: [Field<'_>; 1] = [("signal", FieldValue::U64(1))];
    let sf2: [Field<'_>; 1] = [("signal", FieldValue::U64(2))];
    let sf3: [Field<'_>; 1] = [("signal", FieldValue::U64(3))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf1,
        wall_time_ns: 110,
    });
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf2,
        wall_time_ns: 120,
    });
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf3,
        wall_time_ns: 130,
    });
    sub.on_trace(Trace::SpanExit {
        id: handler,
        duration_ns: 100,
    });
    let paint = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint,
        parent: Some(handler),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 200,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint,
        duration_ns: 1_000,
    });

    let attrs = DirtyDiff.attributions(&sub);
    assert_eq!(attrs.len(), 3, "3 distinct signals → 3 attribution rows");
    // Distinct signal_ids cover {1, 2, 3} exactly.
    let signals: BTreeSet<u64> = attrs.iter().map(|a| a.triggering_signal_id).collect();
    assert_eq!(signals, BTreeSet::from([1, 2, 3]));
    // Every row points to the same paint span and same name.
    for a in &attrs {
        assert_eq!(a.id, paint);
        assert_eq!(a.name, "widget::paint");
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_DIRTY_LAYOUT_SYMMETRY_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DirtyDiff::attributions covers layout::commit (ADR §(g)) symmetric with widget::paint — both names surface attributions when the signal::set ancestor chain is identical
#[test]
fn covers_layout_spans_symmetric_to_paint() {
    if std::env::var("OPENAPP_P4_26D_DIRTY_LAYOUT_SYMMETRY_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26D_DIRTY_LAYOUT_SYMMETRY_REVERT=1 — dirty layout-symmetry revert active"
        );
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    // handler {
    //   signal::set(42)
    // } (exits)
    // layout::commit (parent=handler) — ADR §(g) per-node layout span (P4.15.17)
    // widget::paint (parent=handler)
    let handler = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: handler,
        parent: None,
        name: "event::handler",
        fields: &[],
        wall_time_ns: 100,
    });
    let sf: [Field<'_>; 1] = [("signal", FieldValue::U64(42))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf,
        wall_time_ns: 110,
    });
    sub.on_trace(Trace::SpanExit {
        id: handler,
        duration_ns: 100,
    });
    let layout = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: layout,
        parent: Some(handler),
        name: "layout::commit",
        fields: &[],
        wall_time_ns: 200,
    });
    sub.on_trace(Trace::SpanExit {
        id: layout,
        duration_ns: 1_000,
    });
    let paint = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint,
        parent: Some(handler),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 300,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint,
        duration_ns: 1_000,
    });

    let attrs = DirtyDiff.attributions(&sub);
    // Exactly 2 attributions: one for the layout, one for the paint,
    // each carrying signal_id=42.
    assert_eq!(attrs.len(), 2);
    let to_layout: Vec<_> = attrs.iter().filter(|a| a.id == layout).collect();
    let to_paint: Vec<_> = attrs.iter().filter(|a| a.id == paint).collect();
    assert_eq!(to_layout.len(), 1, "layout attribution present");
    assert_eq!(to_paint.len(), 1, "paint attribution present");
    assert_eq!(to_layout[0].name, "layout::commit");
    assert_eq!(to_layout[0].triggering_signal_id, 42);
    assert_eq!(to_paint[0].name, "widget::paint");
    assert_eq!(to_paint[0].triggering_signal_id, 42);
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_DIRTY_BY_WIDGET_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DirtyDiff::attributions vector groups stably by span id when pivoted on the by-widget axis — distinct paint spans yield distinct group keys and intra-group signal_id ordering matches insertion order of signal::set events
#[test]
fn by_widget_pivot_groups_correctly() {
    if std::env::var("OPENAPP_P4_26D_DIRTY_BY_WIDGET_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_DIRTY_BY_WIDGET_REVERT=1 — dirty by-widget revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    // handler {
    //   signal::set(7)
    //   signal::set(8)
    // }
    // paint_a (parent = handler)
    // paint_b (parent = handler)
    let handler = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: handler,
        parent: None,
        name: "event::handler",
        fields: &[],
        wall_time_ns: 100,
    });
    let sf7: [Field<'_>; 1] = [("signal", FieldValue::U64(7))];
    let sf8: [Field<'_>; 1] = [("signal", FieldValue::U64(8))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf7,
        wall_time_ns: 110,
    });
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf8,
        wall_time_ns: 120,
    });
    sub.on_trace(Trace::SpanExit {
        id: handler,
        duration_ns: 100,
    });
    let paint_a = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint_a,
        parent: Some(handler),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 200,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint_a,
        duration_ns: 1_000,
    });
    let paint_b = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint_b,
        parent: Some(handler),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 300,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint_b,
        duration_ns: 1_000,
    });

    let attrs = DirtyDiff.attributions(&sub);
    assert_eq!(attrs.len(), 4, "2 paints × 2 signals = 4 rows");
    // Pivot by widget id. SpanId is Hash+Eq but not Ord, so use HashMap.
    let mut by_widget: HashMap<SpanId, Vec<&DirtyAttribution>> = HashMap::new();
    for a in &attrs {
        by_widget.entry(a.id).or_default().push(a);
    }
    assert_eq!(by_widget.len(), 2, "two distinct widget keys");
    let paint_a_group = by_widget.get(&paint_a).expect("paint_a group");
    let paint_b_group = by_widget.get(&paint_b).expect("paint_b group");
    assert_eq!(paint_a_group.len(), 2);
    assert_eq!(paint_b_group.len(), 2);
    // Per-group, the signal ids are 7 then 8 (insertion order preserved).
    let a_signals: Vec<u64> = paint_a_group
        .iter()
        .map(|a| a.triggering_signal_id)
        .collect();
    let b_signals: Vec<u64> = paint_b_group
        .iter()
        .map(|a| a.triggering_signal_id)
        .collect();
    assert_eq!(a_signals, vec![7, 8]);
    assert_eq!(b_signals, vec![7, 8]);
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_DIRTY_BY_SIGNAL_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DirtyDiff::attributions vector groups stably by triggering_signal_id when pivoted on the by-signal axis — each signal key has exactly the paint spans triggered by it
#[test]
fn by_signal_pivot_groups_correctly() {
    if std::env::var("OPENAPP_P4_26D_DIRTY_BY_SIGNAL_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_DIRTY_BY_SIGNAL_REVERT=1 — dirty by-signal revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    // handler_a {
    //   signal::set(1)
    //   paint_a (parent = handler_a)
    // }
    // handler_b {
    //   signal::set(2)
    //   paint_b (parent = handler_b)
    // }
    let handler_a = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: handler_a,
        parent: None,
        name: "event::handler",
        fields: &[],
        wall_time_ns: 100,
    });
    let sf1: [Field<'_>; 1] = [("signal", FieldValue::U64(1))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler_a),
        fields: &sf1,
        wall_time_ns: 110,
    });
    let paint_a = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint_a,
        parent: Some(handler_a),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 120,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint_a,
        duration_ns: 1_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: handler_a,
        duration_ns: 200,
    });

    let handler_b = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: handler_b,
        parent: None,
        name: "event::handler",
        fields: &[],
        wall_time_ns: 300,
    });
    let sf2: [Field<'_>; 1] = [("signal", FieldValue::U64(2))];
    sub.on_trace(Trace::Event {
        name: "signal::set",
        parent: Some(handler_b),
        fields: &sf2,
        wall_time_ns: 310,
    });
    let paint_b = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: paint_b,
        parent: Some(handler_b),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 320,
    });
    sub.on_trace(Trace::SpanExit {
        id: paint_b,
        duration_ns: 1_000,
    });
    sub.on_trace(Trace::SpanExit {
        id: handler_b,
        duration_ns: 200,
    });

    let attrs = DirtyDiff.attributions(&sub);
    assert_eq!(attrs.len(), 2, "two paints, each triggered by one signal");
    // Pivot by signal id.
    let mut by_signal: BTreeMap<u64, Vec<&DirtyAttribution>> = BTreeMap::new();
    for a in &attrs {
        by_signal.entry(a.triggering_signal_id).or_default().push(a);
    }
    assert_eq!(by_signal.len(), 2, "two distinct signal keys");
    let g1 = by_signal.get(&1).expect("signal=1 group");
    let g2 = by_signal.get(&2).expect("signal=2 group");
    assert_eq!(g1.len(), 1);
    assert_eq!(g1[0].id, paint_a);
    assert_eq!(g1[0].name, "widget::paint");
    assert_eq!(g2.len(), 1);
    assert_eq!(g2[0].id, paint_b);
    assert_eq!(g2[0].name, "widget::paint");
}
