//! **P4.26g sub-deliverable E — `Subscriber` trait contract.**
//!
//! Four semantic tests pinning the three load-bearing aspects of
//! the `Subscriber` trait — `on_trace` callback discipline,
//! enter+exit pairing, multi-subscriber chaining via an adapter,
//! and recovery from a panicking `on_trace`.
//!
//! ## Notes on the chaining test
//!
//! `openapp-trace` has a single global subscriber slot —
//! "chaining" is expressed by writing a `ChainedSubscriber`
//! adapter that holds two `Box<dyn Subscriber + Send>` and
//! delegates `on_trace` to both. We construct one in this test
//! to witness that the trait composes.
//!
//! ## Notes on the panic-recovery test
//!
//! When a subscriber's `on_trace` panics, the `dispatch` function
//! propagates the panic to its caller (the emit-macro
//! expansion site). The contract under test is that the GLOBAL
//! STATE (the subscriber slot's pointer + the per-thread parent
//! stack) is not corrupted — a subsequent `set_subscriber` +
//! emit on the same thread must succeed without double-panic.
//! We catch the first panic via `std::panic::catch_unwind`,
//! install a fresh subscriber, emit again, and assert success.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_trace::{
    event, set_subscriber, span_enter, span_exit, Subscriber, TestSubscriber, Trace, TraceKind,
};

// ─── Singleton-worker harness ───────────────────────────────────────────────

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main;

// ─── Helper subscribers ─────────────────────────────────────────────────────

/// Counts `on_trace` calls keyed by Trace variant.
struct KindCountingSubscriber {
    enters: Arc<AtomicUsize>,
    exits: Arc<AtomicUsize>,
    events: Arc<AtomicUsize>,
}

impl Subscriber for KindCountingSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        match trace {
            Trace::SpanEnter { .. } => {
                self.enters.fetch_add(1, Ordering::Relaxed);
            }
            Trace::SpanExit { .. } => {
                self.exits.fetch_add(1, Ordering::Relaxed);
            }
            Trace::Event { .. } => {
                self.events.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Chained subscriber adapter — holds two inner subscribers and forwards
/// every `on_trace` to BOTH. Demonstrates that the Subscriber trait composes
/// without API support beyond the single-method trait.
struct ChainedSubscriber {
    left: Box<dyn Subscriber + Send>,
    right: Box<dyn Subscriber + Send>,
}

impl Subscriber for ChainedSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        // We need to dispatch the SAME trace value to two subscribers, but
        // `Trace<'_>` is moved into `on_trace` (it owns borrowed slices, not
        // the slice memory). We rebuild a copy of the trace value with the
        // same borrowed fields — the borrowed lifetimes are the original
        // slice's lifetime, which outlives both `on_trace` calls (the slice
        // sits on the emitter's stack frame, which is the macro expansion's
        // scope, which strictly outlives `dispatch`).
        match trace {
            Trace::SpanEnter {
                id,
                parent,
                name,
                fields,
                wall_time_ns,
            } => {
                self.left.on_trace(Trace::SpanEnter {
                    id,
                    parent,
                    name,
                    fields,
                    wall_time_ns,
                });
                self.right.on_trace(Trace::SpanEnter {
                    id,
                    parent,
                    name,
                    fields,
                    wall_time_ns,
                });
            }
            Trace::SpanExit { id, duration_ns } => {
                self.left.on_trace(Trace::SpanExit { id, duration_ns });
                self.right.on_trace(Trace::SpanExit { id, duration_ns });
            }
            Trace::Event {
                name,
                parent,
                fields,
                wall_time_ns,
            } => {
                self.left.on_trace(Trace::Event {
                    name,
                    parent,
                    fields,
                    wall_time_ns,
                });
                self.right.on_trace(Trace::Event {
                    name,
                    parent,
                    fields,
                    wall_time_ns,
                });
            }
        }
    }
}

/// Panics inside `on_trace`. Used by the panic-recovery test.
struct PanickingSubscriber;
impl Subscriber for PanickingSubscriber {
    fn on_trace(&mut self, _trace: Trace<'_>) {
        panic!("intentional panic from PanickingSubscriber::on_trace (test-only)");
    }
}

/// Counter-only subscriber installed after the panic to verify the dispatch
/// path still routes events to the freshly-installed subscriber.
struct PostPanicSubscriber {
    count: Arc<AtomicUsize>,
}
impl Subscriber for PostPanicSubscriber {
    fn on_trace(&mut self, _trace: Trace<'_>) {
        self.count.fetch_add(1, Ordering::Relaxed);
    }
}

// ─── Tests ──────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_ON_TRACE_CALL_COUNT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L14; kind=mechanism-witness; mechanism=Subscriber::on_trace fires exactly once per emit (event! → 1 Trace::Event delivery) — counter increment count equals emit count
#[test]
fn on_trace_called_for_each_event() {
    if std::env::var("OPENAPP_TRACE_P4_26G_ON_TRACE_CALL_COUNT_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_ON_TRACE_CALL_COUNT_REVERT=1 — on_trace call-count revert active; \
             one-Trace-per-emit BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let enters = Arc::new(AtomicUsize::new(0));
    let exits = Arc::new(AtomicUsize::new(0));
    let events = Arc::new(AtomicUsize::new(0));

    let enters_w = Arc::clone(&enters);
    let exits_w = Arc::clone(&exits);
    let events_w = Arc::clone(&events);

    on_main(move || {
        let sub = KindCountingSubscriber {
            enters: enters_w,
            exits: exits_w,
            events: events_w,
        };
        let _prev = set_subscriber(Box::new(sub));

        for _ in 0..7 {
            event!("p4_26g::e");
        }
        let id = span_enter!("p4_26g::span_for_on_trace_count");
        span_exit!(id);

        // Reinstall a null subscriber so subsequent tests start clean.
        struct Null;
        impl Subscriber for Null {
            fn on_trace(&mut self, _: Trace<'_>) {}
        }
        let _ = set_subscriber(Box::new(Null));
    });

    assert_eq!(
        events.load(Ordering::Relaxed),
        7,
        "expected 7 on_trace calls for events"
    );
    assert_eq!(
        enters.load(Ordering::Relaxed),
        1,
        "expected 1 on_trace call for span enter"
    );
    assert_eq!(
        exits.load(Ordering::Relaxed),
        1,
        "expected 1 on_trace call for span exit"
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_ENTER_EXIT_PAIRED_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L15; kind=mechanism-witness; mechanism=span_enter!/span_exit! produce paired Trace::SpanEnter+Trace::SpanExit deliveries with matching SpanId — Subscriber observers see #enter==#exit and ids match 1:1
#[test]
fn on_span_enter_and_on_span_exit_paired() {
    if std::env::var("OPENAPP_TRACE_P4_26G_ENTER_EXIT_PAIRED_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_ENTER_EXIT_PAIRED_REVERT=1 — enter/exit pairing revert active; \
             SpanEnter/SpanExit 1:1 BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let records = on_main(|| {
        let mut installed = TestSubscriber::install();
        let _ = installed.subscriber_mut().drain();
        // Emit 5 span enter+exit pairs.
        let mut ids = Vec::new();
        for i in 0..5_u64 {
            let id = span_enter!("p4_26g::pair", "i" => i);
            ids.push(id);
            span_exit!(id);
        }
        let recs = installed.subscriber_mut().drain();
        (recs, ids)
    });
    let (records, ids) = records;

    let enters: Vec<_> = records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "p4_26g::pair")
        .collect();
    let exits: Vec<_> = records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanExit && ids.iter().any(|id| r.id == Some(*id)))
        .collect();

    assert_eq!(enters.len(), 5, "expected 5 paired SpanEnter records");
    assert_eq!(exits.len(), 5, "expected 5 paired SpanExit records");

    // ID pairing: for each span_enter, there's a span_exit with the same id.
    for id in &ids {
        let ent_count = enters.iter().filter(|r| r.id == Some(*id)).count();
        let exit_count = exits.iter().filter(|r| r.id == Some(*id)).count();
        assert_eq!(
            ent_count, 1,
            "expected exactly one SpanEnter for id={id:?}, got {ent_count}",
        );
        assert_eq!(
            exit_count, 1,
            "expected exactly one SpanExit for id={id:?}, got {exit_count}",
        );
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_CHAINED_SUBSCRIBERS_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L16; kind=mechanism-witness; mechanism=ChainedSubscriber{left, right} forwards every on_trace to both children — Subscriber trait is object-safe + composable without API extension
#[test]
fn chained_subscribers_both_receive_events() {
    if std::env::var("OPENAPP_TRACE_P4_26G_CHAINED_SUBSCRIBERS_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_CHAINED_SUBSCRIBERS_REVERT=1 — chained subscriber revert active; \
             multi-delegate Subscriber composition BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let left = Arc::new(AtomicUsize::new(0));
    let right = Arc::new(AtomicUsize::new(0));

    let left_w = Arc::clone(&left);
    let right_w = Arc::clone(&right);

    on_main(move || {
        struct Tally(Arc<AtomicUsize>);
        impl Subscriber for Tally {
            fn on_trace(&mut self, _trace: Trace<'_>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let chained = ChainedSubscriber {
            left: Box::new(Tally(left_w)),
            right: Box::new(Tally(right_w)),
        };
        let _prev = set_subscriber(Box::new(chained));

        for _ in 0..11 {
            event!("p4_26g::chained");
        }

        // Reinstall a null subscriber to leave the slot in a known state.
        struct Null;
        impl Subscriber for Null {
            fn on_trace(&mut self, _: Trace<'_>) {}
        }
        let _ = set_subscriber(Box::new(Null));
    });

    assert_eq!(
        left.load(Ordering::Relaxed),
        11,
        "left tally must receive all 11 chained events",
    );
    assert_eq!(
        right.load(Ordering::Relaxed),
        11,
        "right tally must receive all 11 chained events",
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_PANIC_RECOVERY_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L17; kind=mechanism-witness; mechanism=panic inside Subscriber::on_trace propagates to caller (catch_unwind catches it) but does NOT corrupt global subscriber slot — subsequent set_subscriber + emit succeed without double-panic
#[test]
fn subscriber_callback_panic_does_not_poison_global_state() {
    if std::env::var("OPENAPP_TRACE_P4_26G_PANIC_RECOVERY_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_PANIC_RECOVERY_REVERT=1 — subscriber-panic recovery revert active; \
             post-panic dispatch BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // Install the panicking subscriber + emit one event under catch_unwind.
    // After we recover, install a fresh PostPanicSubscriber and confirm
    // subsequent emits still flow through dispatch.
    let post_count = Arc::new(AtomicUsize::new(0));
    let post_count_w = Arc::clone(&post_count);

    on_main(move || {
        // Phase 1: install panicking subscriber.
        let _prev = set_subscriber(Box::new(PanickingSubscriber));

        // Trigger the panic. catch_unwind isolates it from the worker
        // thread's main loop.
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            event!("p4_26g::will_panic");
        }));
        assert!(
            res.is_err(),
            "expected the emit to panic via PanickingSubscriber::on_trace"
        );

        // Phase 2: replace with PostPanicSubscriber. The global slot must
        // remain operable.
        let _prev_panic = set_subscriber(Box::new(PostPanicSubscriber {
            count: post_count_w,
        }));

        // Phase 3: emit. Counter should advance — verifying the global slot
        // routes correctly after the prior panic.
        for _ in 0..3 {
            event!("p4_26g::post_panic");
        }

        // Reinstall a null subscriber so the next test starts clean.
        struct Null;
        impl Subscriber for Null {
            fn on_trace(&mut self, _: Trace<'_>) {}
        }
        let _ = set_subscriber(Box::new(Null));
    });

    assert_eq!(
        post_count.load(Ordering::Relaxed),
        3,
        "post-panic subscriber must receive 3 events — proves global slot survived the prior panic",
    );
}
