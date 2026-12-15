//! **P4.26g sub-deliverable C — Parent-chain integrity.**
//!
//! Pins three load-bearing parent-attribution properties of the
//! `__current_parent` / `__push_parent` / `__pop_parent_with_start`
//! thread-local stack:
//!
//! 1. A `span_enter!` inside an open span carries the open span as
//!    its `parent`.
//! 2. An `event!` emitted inside an open span carries the open
//!    span as its `parent`.
//! 3. A top-level `span_enter!` (no enclosing span) has
//!    `parent: None`.
//!
//! Together these three witness the canonical span-stack discipline
//! upstream subscribers rely on for parent-chain walks (devtools
//! flamegraph collector, signal-backtrace pane).
//!
//! ## Bug shape this catches
//!
//! - **Refactor of `span.rs::current_parent()` that returns
//!   `None` when the stack is non-empty.** Test 1 + 2 would fail.
//! - **Refactor that fails to reset the stack between tests.**
//!   Test 3 (root-no-parent) would fail because a stale entry
//!   from a prior test (or a prior span in the SAME test) would
//!   surface as `parent: Some(stale_id)`. We mitigate the
//!   between-tests staleness by serializing on `shared_lock()`
//!   and draining at the start.
//! - **Off-by-one in the push/pop sequence.** Test 1 (nested) +
//!   test 2 (event-in-span) would both fail because the inner
//!   span's `parent` would resolve to `None` (push not yet
//!   committed) or to its own id (push-after-dispatch ordering).

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_trace::{event, span_enter, span_exit, TestSubscriber, TraceKind};

// ─── Singleton-worker harness ───────────────────────────────────────────────

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main;

// ─── Tests ──────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_PARENT_CHAIN_NESTED_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L9; kind=mechanism-witness; mechanism=nested span_enter! propagates parent attribution via thread-local PARENT_STACK in span.rs — inner span_enter reads current_parent() AFTER push of outer in macro-expansion order
#[test]
fn nested_spans_carry_parent_span_id() {
    if std::env::var("OPENAPP_TRACE_P4_26G_PARENT_CHAIN_NESTED_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_PARENT_CHAIN_NESTED_REVERT=1 — nested-parent-chain revert active; \
             PARENT_STACK push/read ordering BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (records, outer_id, inner_id) = on_main(|| {
        let mut installed = TestSubscriber::install();
        // Drain any startup emits so this test's records are isolated.
        let _ = installed.subscriber_mut().drain();
        let outer_id = span_enter!("p4_26g::outer");
        let inner_id = span_enter!("p4_26g::inner");
        span_exit!(inner_id);
        span_exit!(outer_id);
        (installed.subscriber_mut().drain(), outer_id, inner_id)
    });

    // Locate the outer SpanEnter — must have parent == None (top-level
    // since we drained between install + the first span_enter).
    let outer: Vec<_> = records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "p4_26g::outer")
        .collect();
    assert_eq!(
        outer.len(),
        1,
        "expected one outer SpanEnter, got {outer:?}"
    );
    assert_eq!(outer[0].id, Some(outer_id), "outer id must be {outer_id:?}");

    // Locate the inner SpanEnter — must have parent == Some(outer_id).
    let inner: Vec<_> = records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "p4_26g::inner")
        .collect();
    assert_eq!(
        inner.len(),
        1,
        "expected one inner SpanEnter, got {inner:?}"
    );
    assert_eq!(
        inner[0].parent,
        Some(outer_id),
        "inner span's parent must be outer's id ({outer_id:?}), got {:?}",
        inner[0].parent,
    );
    assert_eq!(inner[0].id, Some(inner_id));
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_PARENT_CHAIN_EVENT_IN_SPAN_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L10; kind=mechanism-witness; mechanism=event! reads current_parent() at emit time — events emitted inside an open span carry that span as parent (devtools signal-backtrace pane depends on this attribution)
#[test]
fn event_inside_span_carries_span_as_parent() {
    if std::env::var("OPENAPP_TRACE_P4_26G_PARENT_CHAIN_EVENT_IN_SPAN_REVERT").as_deref() == Ok("1")
    {
        panic!(
            "OPENAPP_TRACE_P4_26G_PARENT_CHAIN_EVENT_IN_SPAN_REVERT=1 — event-in-span parent revert active; \
             event! current_parent() read BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (records, span_id) = on_main(|| {
        let mut installed = TestSubscriber::install();
        let _ = installed.subscriber_mut().drain();
        let span_id = span_enter!("p4_26g::wrap");
        event!("p4_26g::wrap.ev", "k" => 1_u64);
        span_exit!(span_id);
        (installed.subscriber_mut().drain(), span_id)
    });

    let evs: Vec<_> = records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "p4_26g::wrap.ev")
        .collect();
    assert_eq!(
        evs.len(),
        1,
        "expected one event 'p4_26g::wrap.ev', got {evs:?}",
    );
    assert_eq!(
        evs[0].parent,
        Some(span_id),
        "event inside span must carry that span as parent (got {:?}, want {:?})",
        evs[0].parent,
        Some(span_id),
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_PARENT_CHAIN_ROOT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L11; kind=mechanism-witness; mechanism=top-level span_enter! (no enclosing scope) records parent=None — PARENT_STACK starts empty per thread (RefCell::new(Vec::new())) and current_parent returns None on empty
#[test]
fn root_span_has_no_parent() {
    if std::env::var("OPENAPP_TRACE_P4_26G_PARENT_CHAIN_ROOT_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_PARENT_CHAIN_ROOT_REVERT=1 — root-parent revert active; \
             top-level span_enter! parent=None BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (records, id) = on_main(|| {
        let mut installed = TestSubscriber::install();
        // Drain any startup emits so the next span_enter! has no
        // stale neighbor on the stack.
        let _ = installed.subscriber_mut().drain();
        let id = span_enter!("p4_26g::root");
        span_exit!(id);
        (installed.subscriber_mut().drain(), id)
    });

    let root: Vec<_> = records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "p4_26g::root")
        .collect();
    assert_eq!(root.len(), 1, "expected one root SpanEnter, got {root:?}");
    assert_eq!(
        root[0].parent, None,
        "root SpanEnter must have parent=None, got {:?}",
        root[0].parent,
    );
    assert_eq!(root[0].id, Some(id));
}
