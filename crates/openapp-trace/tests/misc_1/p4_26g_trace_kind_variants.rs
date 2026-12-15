//! **P4.26g sub-deliverable A — `TraceKind` variant tests.**
//!
//! Pins that the three variants of `TraceKind` (`SpanEnter`,
//! `SpanExit`, `Event`) are each produced by the correct emit path
//! and surface unchanged on the `TraceRecord` captured by the
//! reference `TestSubscriber`. Every variant of every public enum
//! reachable through the macro surface MUST carry at least one
//! dedicated semantic test — this file covers `TraceKind`.
//!
//! ## Why per-variant coverage
//!
//! `TraceKind` is the discriminator subscribers use to route
//! records (ring buffer eviction policies, devtools pane filtering,
//! flamegraph collectors). A refactor that, say, accidentally maps
//! a `Trace::Event` to a `TraceKind::SpanEnter` would scramble
//! every downstream filter without producing a build-time error
//! (both kinds carry the same field shape). The three tests below
//! catch that bug shape directly.
//!
//! ## Thread-affinity
//!
//! Per ARCH §15.2 / `subscriber.rs` SAFETY doc, `set_subscriber`
//! and `dispatch` must run on the SAME thread; the libtest harness
//! spawns a fresh OS thread per `#[test]`, so all tests in this
//! file dispatch onto a singleton worker thread via
//! `on_main(...)`. This mirrors the pattern in
//! `tests/trace_tests.rs`.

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

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_TRACE_KIND_SPAN_ENTER_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=span_enter! macro emits Trace::SpanEnter, which TestSubscriber records as TraceKind::SpanEnter (per test_subscriber.rs from_borrowed)
#[test]
fn span_enter_records_carry_correct_kind() {
    if std::env::var("OPENAPP_TRACE_P4_26G_TRACE_KIND_SPAN_ENTER_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_TRACE_KIND_SPAN_ENTER_REVERT=1 — span_enter!→TraceKind::SpanEnter \
             routing revert active; per-variant binding violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let records = on_main(|| {
        let mut installed = TestSubscriber::install();
        let id = span_enter!("p4_26g::A");
        span_exit!(id);
        installed.subscriber_mut().drain()
    });

    let enters: Vec<_> = records
        .iter()
        .filter(|r| r.name == "p4_26g::A" && r.kind == TraceKind::SpanEnter)
        .collect();
    assert_eq!(
        enters.len(),
        1,
        "exactly one SpanEnter record expected for span 'p4_26g::A', got {enters:?}",
    );
    assert_eq!(
        enters[0].kind,
        TraceKind::SpanEnter,
        "kind discriminator must be SpanEnter (not Event/SpanExit)",
    );
    // SpanEnter carries an id; assert the id is populated (not None).
    assert!(
        enters[0].id.is_some(),
        "SpanEnter record must carry its allocated id, got None",
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_TRACE_KIND_SPAN_EXIT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L2; kind=mechanism-witness; mechanism=span_exit! macro emits Trace::SpanExit, which TestSubscriber records as TraceKind::SpanExit with duration_ns populated (per test_subscriber.rs from_borrowed)
#[test]
fn span_exit_records_carry_correct_kind() {
    if std::env::var("OPENAPP_TRACE_P4_26G_TRACE_KIND_SPAN_EXIT_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_TRACE_KIND_SPAN_EXIT_REVERT=1 — span_exit!→TraceKind::SpanExit \
             routing revert active; per-variant binding violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (records, id) = on_main(|| {
        let mut installed = TestSubscriber::install();
        let id = span_enter!("p4_26g::B");
        span_exit!(id);
        (installed.subscriber_mut().drain(), id)
    });

    let exits: Vec<_> = records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanExit && r.id == Some(id))
        .collect();
    assert_eq!(
        exits.len(),
        1,
        "exactly one SpanExit record expected for id {id:?}, got {exits:?}",
    );
    assert_eq!(
        exits[0].kind,
        TraceKind::SpanExit,
        "kind discriminator must be SpanExit (not Event/SpanEnter)",
    );
    // duration_ns is the SpanExit-distinctive payload; assert it's Some.
    assert!(
        exits[0].duration_ns.is_some(),
        "SpanExit record must carry duration_ns, got None",
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_TRACE_KIND_EVENT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=event! macro emits Trace::Event, which TestSubscriber records as TraceKind::Event with id=None (per test_subscriber.rs from_borrowed)
#[test]
fn event_records_carry_correct_kind() {
    if std::env::var("OPENAPP_TRACE_P4_26G_TRACE_KIND_EVENT_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_TRACE_KIND_EVENT_REVERT=1 — event!→TraceKind::Event \
             routing revert active; per-variant binding violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let records = on_main(|| {
        let mut installed = TestSubscriber::install();
        event!("p4_26g::ev");
        installed.subscriber_mut().drain()
    });

    let evs: Vec<_> = records
        .iter()
        .filter(|r| r.name == "p4_26g::ev" && r.kind == TraceKind::Event)
        .collect();
    assert_eq!(
        evs.len(),
        1,
        "exactly one Event record expected for 'p4_26g::ev', got {evs:?}",
    );
    assert_eq!(
        evs[0].kind,
        TraceKind::Event,
        "kind discriminator must be Event (not SpanEnter/SpanExit)",
    );
    // Per from_borrowed, Event carries id=None (the id field is span-specific).
    assert!(
        evs[0].id.is_none(),
        "Event record must NOT carry a span id (Event has parent attribution only), got {:?}",
        evs[0].id,
    );
}
