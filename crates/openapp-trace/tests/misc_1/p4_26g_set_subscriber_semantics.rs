//! **P4.26g sub-deliverable H — Subscriber replacement semantics.**
//!
//! Two semantic invariants of `set_subscriber`:
//!
//! 1. **Returns the prior subscriber.** When a subscriber is
//!    already installed, calling `set_subscriber(new)` must
//!    return `Some(prior)` — the caller can then chain or store
//!    the prior subscriber. The very first call (with an empty
//!    slot) returns `None`. (We can't reliably assert the
//!    first-call shape in a test process where other tests have
//!    already touched the slot; we instead pin "subscriber-aware
//!    install" returns Some(...) and the returned Box's
//!    `on_trace` still works.)
//!
//! 2. **Routes subsequent events to the new subscriber.** After
//!    a swap, every `event!` / `span_enter!` lands on the NEW
//!    subscriber, not the prior one. The prior subscriber, now
//!    held by the caller, receives zero further events.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_trace::{event, set_subscriber, Subscriber, Trace};

// ─── Singleton-worker harness ───────────────────────────────────────────────

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main;

// ─── Helper subscriber that counts via shared Arc<AtomicUsize> ──────────────

struct TagSubscriber {
    /// Counter the subscriber increments on every `on_trace`. We hold an
    /// `Arc` so the test thread retains observability after the
    /// subscriber is moved into the global slot.
    count: Arc<AtomicUsize>,
}

impl Subscriber for TagSubscriber {
    fn on_trace(&mut self, _trace: Trace<'_>) {
        self.count.fetch_add(1, Ordering::Relaxed);
    }
}

// ─── Tests ──────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_SET_SUBSCRIBER_RETURNS_PRIOR_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L20; kind=mechanism-witness; mechanism=set_subscriber swaps the AtomicPtr-backed slot and returns the prior Box (subscriber.rs::set_subscriber AcqRel swap path) — caller can take ownership of the prior to chain or drop
#[test]
fn set_subscriber_returns_prior() {
    if std::env::var("OPENAPP_TRACE_P4_26G_SET_SUBSCRIBER_RETURNS_PRIOR_REVERT").as_deref()
        == Ok("1")
    {
        panic!(
            "OPENAPP_TRACE_P4_26G_SET_SUBSCRIBER_RETURNS_PRIOR_REVERT=1 — set_subscriber prior-return \
             revert active; AtomicPtr swap return BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let count_a = Arc::new(AtomicUsize::new(0));
    let count_a_w = Arc::clone(&count_a);

    on_main(move || {
        // Install A; capture whatever prior was there (may be None or some
        // residual subscriber from earlier tests in this process).
        let a = TagSubscriber { count: count_a_w };
        let _prior_to_a = set_subscriber(Box::new(a));

        // Install B; the swap MUST return Some(A). We don't try to
        // downcast — we just assert it's Some and that calling on_trace
        // on the returned Box still works (no UB, no double-free).
        struct B;
        impl Subscriber for B {
            fn on_trace(&mut self, _: Trace<'_>) {}
        }
        let returned = set_subscriber(Box::new(B));
        assert!(
            returned.is_some(),
            "set_subscriber must return Some(prior) when a subscriber was previously installed",
        );

        // Exercise the returned subscriber's on_trace by hand — proves
        // the Box is intact (not dangling). We feed it a synthetic Event
        // with an empty fields slice.
        let mut prior = returned.expect("just checked");
        let fields: [(&'static str, openapp_trace::FieldValue<'_>); 0] = [];
        prior.on_trace(Trace::Event {
            name: "p4_26g::synthetic",
            parent: None,
            fields: &fields,
            wall_time_ns: 0,
        });

        // Restore null state.
        struct Null;
        impl Subscriber for Null {
            fn on_trace(&mut self, _: Trace<'_>) {}
        }
        let _ = set_subscriber(Box::new(Null));
    });

    // count_a should have advanced by exactly 1 — the synthetic on_trace
    // we ran via the returned Box. If the returned Box were corrupted (the
    // wrong subscriber type), this counter wouldn't move.
    assert_eq!(
        count_a.load(Ordering::Relaxed),
        1,
        "the returned 'prior' subscriber must be the A we installed (its counter advances on the \
         synthetic on_trace call), not a different / dangling pointer",
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_P4_26G_SET_SUBSCRIBER_ROUTING_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L21; kind=mechanism-witness; mechanism=after set_subscriber(B) all subsequent dispatch loads land on B exclusively — the AtomicPtr Acquire load reads the freshly-stored pointer per the memory-ordering contract in subscriber.rs
#[test]
fn set_subscriber_routes_subsequent_events_to_new() {
    if std::env::var("OPENAPP_TRACE_P4_26G_SET_SUBSCRIBER_ROUTING_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_TRACE_P4_26G_SET_SUBSCRIBER_ROUTING_REVERT=1 — post-swap routing revert active; \
             AtomicPtr load-Acquire visibility BINDING violated"
        );
    }
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let count_a = Arc::new(AtomicUsize::new(0));
    let count_b = Arc::new(AtomicUsize::new(0));

    let count_a_w = Arc::clone(&count_a);
    let count_b_w = Arc::clone(&count_b);

    on_main(move || {
        // Install A, emit N events.
        let _ = set_subscriber(Box::new(TagSubscriber { count: count_a_w }));
        const N: usize = 5;
        for _ in 0..N {
            event!("p4_26g::route");
        }

        // Swap to B.
        let _prior = set_subscriber(Box::new(TagSubscriber { count: count_b_w }));

        // Emit M more events; they must land on B.
        const M: usize = 9;
        for _ in 0..M {
            event!("p4_26g::route");
        }

        // Restore null to leave the slot in a known state.
        struct Null;
        impl Subscriber for Null {
            fn on_trace(&mut self, _: Trace<'_>) {}
        }
        let _ = set_subscriber(Box::new(Null));
    });

    assert_eq!(
        count_a.load(Ordering::Relaxed),
        5,
        "A should have received exactly the 5 events emitted while it was installed",
    );
    assert_eq!(
        count_b.load(Ordering::Relaxed),
        9,
        "B should have received exactly the 9 events emitted AFTER the swap (not the prior 5)",
    );
}
