//! P4.26h / dr-04 — reentrant dispatch suppression and recovery.
//!
//! The trace soundness repair deliberately drops dispatches attempted from
//! inside a subscriber callback: recursively borrowing the same subscriber
//! mutably would be undefined behavior. An outer callback attempts a nested
//! dispatch; it must run exactly once, return without deadlock, and leave
//! the slot usable by the next subscriber. The nested event is intentionally
//! not delivered (openapp-trace/src/subscriber.rs, IN_DISPATCH).
//!
//! The second witness retains the independent concurrent ring-write contract.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};

use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

// ───────────────────────────────────────────────────────────────────
// Test 1 — Re-entrant signal write inside subscriber's on_trace.
// ───────────────────────────────────────────────────────────────────

/// A subscriber whose `on_trace` recursively emits ANOTHER trace
/// event via `openapp_trace::__dispatch`, simulating a user callback
/// that itself triggers further trace activity (e.g., a Signal write
/// inside the subscriber that fires another `signal::set` per
/// `crates/openapp-signals/src/signal.rs:259-267`). If the trace
/// primitive holds any lock across the user callback, the recursive
/// emit deadlocks here.
///
/// The recursion is bounded by `depth` to prevent infinite spinning;
/// the test asserts that only the outer callback is delivered, then checks
/// that a subsequent subscriber can receive events normally.
struct ReEntrantSubscriber {
    depth: AtomicUsize,
    max_depth_observed: Arc<AtomicUsize>,
    calls: Arc<AtomicUsize>,
}

const MAX_DEPTH: usize = 3;

impl Subscriber for ReEntrantSubscriber {
    fn on_trace(&mut self, _trace: Trace<'_>) {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let d = self.depth.fetch_add(1, Ordering::Relaxed);
        // Track the deepest level we observed.
        let prev = self.max_depth_observed.load(Ordering::Relaxed);
        if d > prev {
            self.max_depth_observed.store(d, Ordering::Relaxed);
        }
        if d >= MAX_DEPTH {
            // Saturate so we don't infinite-loop.
            return;
        }
        // Re-entrant emit: fires ANOTHER trace event that routes back
        // through __dispatch into THIS same on_trace. If openapp-trace
        // held a lock across the call (e.g., a Mutex around the
        // subscriber slot or a recursive lock guard), this dispatch
        // would deadlock.
        let fields: [Field<'_>; 1] = [("depth", FieldValue::U64(d as u64 + 1))];
        openapp_trace::__dispatch(Trace::Event {
            name: "re_entrant.simulated_signal_set",
            parent: None,
            fields: &fields,
            wall_time_ns: d as u64,
        });
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_REENTRANT_SIGNAL_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=fault-tolerance-witness; mechanism=DevTools suppresses a nested trace dispatch inside subscriber on_trace without deadlock or mutable aliasing and permits subsequent delivery; flake-tolerated=fault-injection
#[test]
fn re_entrant_signal_write_inside_subscriber_does_not_deadlock() {
    if std::env::var("OPENAPP_P4_26H_REENTRANT_SIGNAL_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26H_REENTRANT_SIGNAL_REVERT=1 — re-entrant-signal survival revert active"
        );
    }

    let max_depth_observed = Arc::new(AtomicUsize::new(0));

    let calls = Arc::new(AtomicUsize::new(0));
    let sub = ReEntrantSubscriber {
        calls: Arc::clone(&calls),
        depth: AtomicUsize::new(0),
        max_depth_observed: Arc::clone(&max_depth_observed),
    };
    let _prev = openapp_trace::set_subscriber(Box::new(sub));

    // Drive an outer emit. The subscriber's on_trace recursively
    // emits ANOTHER trace event via __dispatch — if the trace
    // primitive (subscriber slot) held a lock across the callback,
    // the recursive __dispatch would deadlock here (the test would
    // hang). The recursion saturates at MAX_DEPTH.
    let outer_fields: [Field<'_>; 1] = [("level", FieldValue::U64(0))];
    openapp_trace::__dispatch(Trace::Event {
        name: "re_entrant.outer_signal_set",
        parent: None,
        fields: &outer_fields,
        wall_time_ns: 0,
    });

    // The soundness repair in trace::dispatch deliberately suppresses nested
    // delivery: a second &mut Subscriber would alias the live callback.
    // Pin both delivery of the outer event and suppression of the nested one;
    // returning from dispatch proves this policy does not deadlock.
    assert_eq!(
        calls.load(Ordering::Relaxed),
        1,
        "outer callback must run exactly once; nested dispatch is suppressed"
    );
    assert_eq!(
        max_depth_observed.load(Ordering::Relaxed),
        0,
        "subscriber must never be recursively mutably borrowed"
    );

    // Swap in a counting subscriber and verify post-recovery emit
    // lands — proves the slot survived the re-entrancy intact.
    let count = Arc::new(AtomicUsize::new(0));
    let counter_n = Arc::clone(&count);
    struct Counter {
        n: Arc<AtomicUsize>,
    }
    impl Subscriber for Counter {
        fn on_trace(&mut self, _trace: Trace<'_>) {
            self.n.fetch_add(1, Ordering::Relaxed);
        }
    }
    let _ = openapp_trace::set_subscriber(Box::new(Counter { n: counter_n }));

    let post_fields: [Field<'_>; 1] = [("post_recovery", FieldValue::U64(1))];
    openapp_trace::__dispatch(Trace::Event {
        name: "post_recovery_signal_set",
        parent: None,
        fields: &post_fields,
        wall_time_ns: 100,
    });
    assert!(
        count.load(Ordering::Relaxed) >= 1,
        "post-recovery emit MUST land in the new subscriber — \
         the re-entrant chain did not poison the trace slot"
    );
}

// ───────────────────────────────────────────────────────────────────
// Test 2 — Concurrent signal writes from N threads through an
// Arc<Mutex<DevToolsSubscriber>>. Mirrors P4.26c's
// `ten_threads_thousand_events_each_no_panic_no_loss` shape, but the
// emit shape is the subscriber's `on_trace` directly (NOT through the
// `event!` macro — that asserts main-thread per the openapp-trace
// contract).
// ───────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_CONCURRENT_SIGNAL_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=fault-tolerance-witness; mechanism=DevTools survives concurrent on_trace calls from N threads coordinating through an Arc<Mutex<DevToolsSubscriber>> and reports outcome-a: no deadlock; every emit lands in the ring; the user-opt-in Mutex is the cross-thread coordination shape per ARCH §15.2; flake-tolerated=concurrency:4-threads
#[test]
fn concurrent_signal_writes_from_subscriber_and_main_thread() {
    if std::env::var("OPENAPP_P4_26H_CONCURRENT_SIGNAL_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26H_CONCURRENT_SIGNAL_REVERT=1 — concurrent-signal-writes revert active"
        );
    }

    const N_THREADS: usize = 4;
    const N_EVENTS_PER_THREAD: u64 = 100;

    // Capacity high enough that no eviction happens — every emit
    // observable.
    let sub = Arc::new(Mutex::new(DevToolsSubscriber::with_capacity(
        (N_THREADS as u64 * N_EVENTS_PER_THREAD + 100) as usize,
    )));

    // Barrier coordinates first-emit synchronization across all
    // threads. No sleep-based timing.
    let barrier = Arc::new(Barrier::new(N_THREADS + 1));

    let handles: Vec<_> = (0..N_THREADS)
        .map(|tid| {
            let sub = Arc::clone(&sub);
            let b = Arc::clone(&barrier);
            std::thread::spawn(move || {
                b.wait();
                for ev in 0..N_EVENTS_PER_THREAD {
                    let fields: [Field<'_>; 2] = [
                        ("tid", FieldValue::U64(tid as u64)),
                        ("ev", FieldValue::U64(ev)),
                    ];
                    sub.lock()
                        .expect("subscriber lock not poisoned")
                        .on_trace(Trace::Event {
                            name: "concurrent.signal_write",
                            parent: None,
                            fields: &fields,
                            wall_time_ns: tid as u64 * 1_000_000 + ev,
                        });
                }
            })
        })
        .collect();

    // Main thread also emits concurrently. The barrier release fires
    // all N+1 threads simultaneously — maximizes contention on the
    // shared Mutex.
    barrier.wait();
    for ev in 0..N_EVENTS_PER_THREAD {
        let fields: [Field<'_>; 2] = [("tid", FieldValue::U64(99)), ("ev", FieldValue::U64(ev))];
        sub.lock()
            .expect("subscriber lock not poisoned (main thread)")
            .on_trace(Trace::Event {
                name: "concurrent.signal_write",
                parent: None,
                fields: &fields,
                wall_time_ns: 99 * 1_000_000 + ev,
            });
    }

    for h in handles {
        h.join()
            .expect("worker thread MUST NOT panic — DevTools survives concurrent emit");
    }

    let guard = sub.lock().expect("post-join sub lock");
    let total_expected = (N_THREADS as u64 + 1) * N_EVENTS_PER_THREAD;
    assert_eq!(
        guard.len() as u64,
        total_expected,
        "every concurrent emit MUST land in the ring without loss — \
         N_THREADS={N_THREADS}, +1 main = {} sources × \
         N_EVENTS_PER_THREAD={N_EVENTS_PER_THREAD}; expected={total_expected}, \
         got={}",
        N_THREADS + 1,
        guard.len()
    );

    // Pin: every (tid, ev) pair MUST be present exactly once. No
    // duplication, no loss.
    let mut seen: std::collections::HashMap<(u64, u64), u32> = std::collections::HashMap::new();
    for rec in guard.records() {
        let mut tid: Option<u64> = None;
        let mut ev: Option<u64> = None;
        for (k, v) in &rec.fields {
            if let openapp_trace::OwnedFieldValue::U64(n) = v {
                if k == "tid" {
                    tid = Some(*n);
                } else if k == "ev" {
                    ev = Some(*n);
                }
            }
        }
        if let (Some(t), Some(e)) = (tid, ev) {
            *seen.entry((t, e)).or_insert(0) += 1;
        }
    }
    assert_eq!(
        seen.len() as u64,
        total_expected,
        "all (tid, ev) pairs unique and present — no duplication or loss"
    );
    for ((t, e), count) in &seen {
        assert_eq!(*count, 1, "(tid={t}, ev={e}) appears exactly once");
    }
}
