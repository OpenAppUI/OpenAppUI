//! P4.26d Sub-deliverable F — `HitTestPane` and `HitTestReplay`
//! cross-query consistency.
//!
//! The canonical hit-test pane and the audit-DT-1 promoted replay pane
//! share the same underlying ring-buffer query. They MUST agree on
//! every observable byte of every shared dispatch. P4.16 test #55
//! (`canonical_and_audit_pane_emit_same_dispatch_path`) pinned a
//! 1-dispatch agreement; this card generalizes the pattern.
//!
//! Pins (the generalization):
//! 1. Canonical pane with `history_len=1` returns the most-recent
//!    dispatch (no earlier dispatches leak in).
//! 2. Replay pane with `history_len=N` returns ALL N dispatches in
//!    recency order (oldest-first within the trailing window per the
//!    canonical FIFO ring).
//! 3. For every shared dispatch, canonical and replay return
//!    byte-identical `PointerDispatch` values (kind / parent /
//!    propagation_path / wall_time_ns / handled_by).
//!
//! ## DOCTRINE — cross-query consistency PATTERN
//!
//! Pattern (reusable for any future query-object pair):
//! 1. Emit M deterministic dispatch events into a shared subscriber.
//! 2. Build BOTH query objects with the SAME `history_len`.
//! 3. Materialize each query's result vector.
//! 4. Assert the two vectors have equal `.len()` AND
//!    field-by-field equality at every index.
//!
//! When a future query type N+1 SHOULD agree with an existing query
//! type on the SAME underlying record (e.g., a future `HitTestAudit`
//! pane sharing the dispatch shape), append a parallel test in this
//! file's pattern. The cross-query consistency property is what allows
//! the audit-DT-1 promotion to be safe: the audit pane is a renaming
//! of the canonical pane's contract.

use openapp_devtools::panes::{HitTestPane, HitTestReplay};
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, SpanId, Subscriber, Trace};

fn alloc_id() -> SpanId {
    openapp_trace::__alloc_span_id()
}

/// Helper: emit 3 dispatches with deterministic wall_time_ns + kind
/// values + nested widget::handle ancestry. Returns the three handle
/// span ids in insertion order.
fn emit_three_dispatches(sub: &mut DevToolsSubscriber) -> (SpanId, SpanId, SpanId) {
    let h1 = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: h1,
        parent: None,
        name: "widget::handle",
        fields: &[],
        wall_time_ns: 1_000,
    });
    let f1: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_down"))];
    sub.on_trace(Trace::Event {
        name: "event::dispatch",
        parent: Some(h1),
        fields: &f1,
        wall_time_ns: 1_010,
    });
    sub.on_trace(Trace::SpanExit {
        id: h1,
        duration_ns: 100,
    });

    let h2 = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: h2,
        parent: None,
        name: "widget::handle",
        fields: &[],
        wall_time_ns: 2_000,
    });
    let f2: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_move"))];
    sub.on_trace(Trace::Event {
        name: "event::dispatch",
        parent: Some(h2),
        fields: &f2,
        wall_time_ns: 2_010,
    });
    sub.on_trace(Trace::SpanExit {
        id: h2,
        duration_ns: 100,
    });

    let h3 = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: h3,
        parent: None,
        name: "widget::handle",
        fields: &[],
        wall_time_ns: 3_000,
    });
    let f3: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_up"))];
    sub.on_trace(Trace::Event {
        name: "event::dispatch",
        parent: Some(h3),
        fields: &f3,
        wall_time_ns: 3_010,
    });
    sub.on_trace(Trace::SpanExit {
        id: h3,
        duration_ns: 100,
    });

    (h1, h2, h3)
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_HIT_CANONICAL_RECENT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=HitTestPane with history_len=1 returns only the most-recent dispatch — the drain_start computation trims to the last history_len entries
#[test]
fn canonical_pane_returns_most_recent_dispatch() {
    if std::env::var("OPENAPP_P4_26D_HIT_CANONICAL_RECENT_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_HIT_CANONICAL_RECENT_REVERT=1 — hit-test canonical-recent revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);
    let (_h1, _h2, h3) = emit_three_dispatches(&mut sub);
    let dispatches = HitTestPane { history_len: 1 }.dispatches(&sub);
    assert_eq!(
        dispatches.len(),
        1,
        "history_len=1 returns only most-recent"
    );
    let d = &dispatches[0];
    // Field-precise: dispatch #3 — PointerUp at wall 3_010, parent = h3.
    assert_eq!(d.kind.as_deref(), Some("mouse_up"));
    assert_eq!(d.wall_time_ns, 3_010);
    assert_eq!(d.parent, Some(h3));
    assert_eq!(d.propagation_path, vec![h3]);
    assert_eq!(d.handled_by, None);
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_HIT_REPLAY_ALL_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=HitTestReplay with history_len>=3 returns all 3 dispatches in oldest-first ring order, preserving wall_time_ns ordering and per-dispatch propagation_path
#[test]
fn replay_pane_returns_all_three_in_recency_order() {
    if std::env::var("OPENAPP_P4_26D_HIT_REPLAY_ALL_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_HIT_REPLAY_ALL_REVERT=1 — hit-test replay-all revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);
    let (h1, h2, h3) = emit_three_dispatches(&mut sub);
    let dispatches = HitTestReplay { history_len: 3 }.dispatches(&sub);
    assert_eq!(dispatches.len(), 3, "history_len=3 returns all three");
    // Dispatch #1: PointerDown, wall 1_010, parent = h1.
    assert_eq!(dispatches[0].kind.as_deref(), Some("mouse_down"));
    assert_eq!(dispatches[0].wall_time_ns, 1_010);
    assert_eq!(dispatches[0].parent, Some(h1));
    assert_eq!(dispatches[0].propagation_path, vec![h1]);
    // Dispatch #2: PointerMove, wall 2_010, parent = h2.
    assert_eq!(dispatches[1].kind.as_deref(), Some("mouse_move"));
    assert_eq!(dispatches[1].wall_time_ns, 2_010);
    assert_eq!(dispatches[1].parent, Some(h2));
    assert_eq!(dispatches[1].propagation_path, vec![h2]);
    // Dispatch #3: PointerUp, wall 3_010, parent = h3.
    assert_eq!(dispatches[2].kind.as_deref(), Some("mouse_up"));
    assert_eq!(dispatches[2].wall_time_ns, 3_010);
    assert_eq!(dispatches[2].parent, Some(h3));
    assert_eq!(dispatches[2].propagation_path, vec![h3]);
    // No handled_by on any (no handled_by field was emitted).
    for d in &dispatches {
        assert_eq!(d.handled_by, None);
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_HIT_CROSS_AGREE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=HitTestPane::dispatches and HitTestReplay::dispatches return byte-identical PointerDispatch shapes for the same underlying event::dispatch records (the audit-DT-1 promotion preserves the canonical pane's contract; see DOCTRINE in module docstring)
#[test]
fn canonical_and_replay_agree_on_shared_dispatches() {
    if std::env::var("OPENAPP_P4_26D_HIT_CROSS_AGREE_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_HIT_CROSS_AGREE_REVERT=1 — hit-test cross-agree revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(50);
    let _ = emit_three_dispatches(&mut sub);
    let canonical = HitTestPane { history_len: 50 }.dispatches(&sub);
    let replay = HitTestReplay { history_len: 50 }.dispatches(&sub);
    assert_eq!(
        canonical.len(),
        replay.len(),
        "canonical and replay must agree on dispatch count"
    );
    assert_eq!(canonical.len(), 3);
    // Byte-identical at every field, every index.
    for (i, (c, r)) in canonical.iter().zip(replay.iter()).enumerate() {
        assert_eq!(c.kind, r.kind, "dispatch[{i}].kind agrees");
        assert_eq!(
            c.wall_time_ns, r.wall_time_ns,
            "dispatch[{i}].wall_time_ns agrees"
        );
        assert_eq!(c.parent, r.parent, "dispatch[{i}].parent agrees");
        assert_eq!(
            c.propagation_path, r.propagation_path,
            "dispatch[{i}].propagation_path agrees"
        );
        assert_eq!(
            c.handled_by, r.handled_by,
            "dispatch[{i}].handled_by agrees"
        );
    }
}
