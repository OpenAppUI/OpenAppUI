//! P4.26j Sub-deliverable A — Ring byte-identical after pane query.
//!
//! Generalizes PLAN §8.5 #41 (`p4_16_no_feedback_loop.rs`) into a full
//! architectural invariant: querying the subscriber from a DevTools pane
//! must NEVER add events back into the subscriber's ring. The previous
//! P4.16 test ran ONE sweep of seven panes; this card runs ALL EIGHT
//! pane queries (FrameFlameGraph, SignalGraph, EventLog, FpsPane,
//! HitTestPane, DirtyDiff, HitTestReplay, SignalBacktrace) and asserts
//! byte-identical ring state before/after.
//!
//! The card spec § Sub-deliverable A names "RepaintChain" as one of the
//! 8 panes; the actual `crates/openapp-devtools/src/inner/panes.rs`
//! surface has `FpsPane` (frame-time histogram) where the spec text
//! mentions RepaintChain. The "RepaintChain" name in
//! `crates/openapp-devtools/src/lib.rs:20` rustdoc is itself stale per
//! the audit-trail correction (the actual panes are the 8 listed in
//! `panes.rs`). This file uses the 8 ACTUAL panes; see impl doc § A for
//! the trace.
//!
//! Both tests in this file are GREEN at HEAD.

use openapp_devtools::panes::{
    DirtyDiff, EventLog, FpsPane, FrameFlameGraph, HitTestPane, HitTestReplay, SignalBacktrace,
    SignalGraph,
};
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace, TraceRecord};

fn alloc_id() -> openapp_trace::SpanId {
    openapp_trace::__alloc_span_id()
}

/// Build a DevToolsSubscriber pre-populated with `frames` frames of
/// realistic trace shape: each frame has 4 nested `widget::paint` spans,
/// 1 `signal::set` event, and a `SpanExit` close.
fn subscriber_with_synthetic_workload(frames: u64) -> DevToolsSubscriber {
    // Capacity = 10 × frames so eviction never trims (we want the test
    // to assert on the FULL ring state, not the post-eviction shape).
    let mut sub = DevToolsSubscriber::with_capacity((frames as usize) * 10 + 100);
    for i in 0_u64..frames {
        let frame = alloc_id();
        sub.on_trace(Trace::SpanEnter {
            id: frame,
            parent: None,
            name: "frame",
            fields: &[],
            wall_time_ns: i * 16_000_000,
        });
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
    sub
}

fn snapshot(sub: &DevToolsSubscriber) -> Vec<TraceRecord> {
    sub.records().cloned().collect()
}

/// Byte-equality on the FIFO-ordered ring contents. `TraceRecord` does
/// not implement `PartialEq` directly (the macro-synthesized `Debug`
/// fields make full equality finicky); we compare the load-bearing
/// fields explicitly, mirroring `p4_16_no_feedback_loop.rs`.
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
            && x.fields.len() == y.fields.len()
    })
}

/// Run all 8 pane queries against the subscriber. Pure-read by contract
/// — every method takes `&DevToolsSubscriber`, no `&mut`.
fn run_all_eight_panes(sub: &DevToolsSubscriber) {
    let _ = FrameFlameGraph { frame_window: 60 }.collect(sub);
    let _ = SignalGraph.writes(sub);
    // P4.7c (Option B): `entries` takes the DevTools window id (complement key);
    // immaterial here — this sweep only pins the pure-read `&self` contract.
    let _ = EventLog.entries(sub, 0);
    let _ = FpsPane { history_len: 60 }.frame_durations(sub);
    let _ = HitTestPane { history_len: 50 }.dispatches(sub);
    let _ = DirtyDiff.attributions(sub);
    let _ = HitTestReplay { history_len: 50 }.dispatches(sub);
    let _ = SignalBacktrace { signal_id: 7 }.entries(sub);
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_FEEDBACK_LOOP_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=All 8 pane queries (FrameFlameGraph/SignalGraph/EventLog/FpsPane/HitTestPane/DirtyDiff/HitTestReplay/SignalBacktrace) take &DevToolsSubscriber (no &mut) so a full sweep leaves the FIFO ring byte-identical per ARCH §15.5 single-scope BINDING; ap19_promoted_in=P4.26l; ap19_owner=staff; ship_audit_section=docs/build/phase4/SHIP_AUDIT.md#devtools-ship-gates
#[test]
fn all_eight_pane_queries_combined_leave_ring_byte_identical() {
    if std::env::var("OPENAPP_DEVTOOLS_FEEDBACK_LOOP_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_DEVTOOLS_FEEDBACK_LOOP_REVERT=1 — feedback-loop revert active; \
             the §15.5 single-scope invariant would be violated"
        );
    }
    let sub = subscriber_with_synthetic_workload(200);
    assert!(
        sub.len() >= 1000,
        "ring populated with >=1000 records (200 frames × ~6 records/frame)"
    );
    let before = snapshot(&sub);
    run_all_eight_panes(&sub);
    let after = snapshot(&sub);
    assert!(
        records_equal(&before, &after),
        "§15.5 invariant — all 8 pane queries must leave the ring byte-identical; \
         drift: before.len()={} after.len()={}",
        before.len(),
        after.len()
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_FEEDBACK_LOOP_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=invariant-witness; mechanism=100 repeated sweeps of all 8 pane queries leave the ring at byte-identical steady state because each pane method only consumes &DevToolsSubscriber per ARCH §15.5 no-feedback-loop BINDING
#[test]
fn repeated_sweeps_do_not_compound_ring_state() {
    if std::env::var("OPENAPP_DEVTOOLS_FEEDBACK_LOOP_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_DEVTOOLS_FEEDBACK_LOOP_REVERT=1 — feedback-loop revert active; \
             100 sweeps would compound ring state"
        );
    }
    let sub = subscriber_with_synthetic_workload(50);
    let baseline = snapshot(&sub);
    let baseline_len = baseline.len();
    for sweep in 0_u32..100 {
        run_all_eight_panes(&sub);
        let after = snapshot(&sub);
        assert!(
            records_equal(&baseline, &after),
            "§15.5 invariant — sweep {sweep} mutated the ring; baseline.len()={baseline_len} \
             after.len()={}",
            after.len()
        );
    }
    let final_state = snapshot(&sub);
    assert_eq!(
        final_state.len(),
        baseline_len,
        "after 100 sweeps the ring length is unchanged"
    );
}
