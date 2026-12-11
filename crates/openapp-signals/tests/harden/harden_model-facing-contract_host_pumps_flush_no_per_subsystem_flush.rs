//! W4 (Q9 / H3) — Model-facing integration contract: the host owns the
//! flush; there is no per-subsystem flush, and `has_pending()` is
//! whole-graph, not model-scoped.
//!
//! Two contracts a model author must internalize:
//!
//!   1. A coalescer produces NO downstream notification until SOMEONE
//!      pumps the global `SignalRuntime::flush()`. There is no scoped /
//!      per-coalescer flush — `flush()` (runtime.rs:149-181) drains the
//!      ENTIRE thread-local graph. The model cannot "flush just my
//!      subsystem."
//!
//!   2. `has_pending()` (runtime.rs:198-206) ORs WHOLE-GRAPH state
//!      (`pending_paint || !dirty_signals.is_empty() || any computation
//!      dirty`). A model author CANNOT use it to answer "does MY coalescer
//!      owe a notification" — an unrelated signal in a DIFFERENT scope
//!      also flips it true. It is a global wake hint, not a model-scoped
//!      readiness check.
//!
//! `cross_thread_channel_poll.rs` demonstrates host-pumped flush but never
//! asserts the ABSENCE of a per-subsystem path nor isolates the H3
//! whole-graph property. This file does both.
//!
//! Band-aid immunity: the no-flush-no-notify leg asserts on a Vec the
//! effect pushes into (len 0 before flush, len 1 after) — a real
//! notification record. The H3 leg asserts on the ACTUAL `has_pending()`
//! return AFTER the coalescer is quiescent: it becomes true again purely
//! because an UNRELATED signal was written, which is the real observable
//! that distinguishes whole-graph from model-scoped.
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// A coalescer is INERT until the host pumps the global flush. M epoch
/// bumps with NO flush leave the downstream Vec empty; the explicit
/// `flush()` is the only thing that produces the notification.
#[test]
fn coalescer_inert_until_host_pumps_flush() {
    let (before, after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let epoch = Signal::new(0_u64);
            let log: Rc<RefCell<Vec<u64>>> = Rc::new(RefCell::new(Vec::new()));
            let log_eff = Rc::clone(&log);
            let _e = guarded_effect({
                let epoch = epoch.clone();
                move || {
                    log_eff.borrow_mut().push(epoch.get());
                }
            });
            log.borrow_mut().clear(); // drop registration push

            // Model emits a frame of mutations. There is NO per-subsystem
            // flush to call — the only flush is the global one, which we
            // deliberately withhold here.
            epoch.set(1);
            epoch.set(2);
            epoch.set(3);

            let before = log.borrow().len();

            // The host finally pumps the ONE global flush.
            SignalRuntime::flush();

            let after = log.borrow().len();
            (before, after)
        })
    });

    assert_eq!(
        before, 0,
        "no downstream notification may fire before the host pumps \
         flush() — the model cannot self-flush its subsystem"
    );
    assert_eq!(
        after, 1,
        "the single global flush is what produces the (coalesced) \
         notification"
    );
}

/// `has_pending()` is WHOLE-GRAPH (H3). With the coalescer fully flushed
/// and quiescent, writing an UNRELATED signal in a DIFFERENT scope flips
/// `has_pending()` back to true — proving it cannot be read as a
/// per-coalescer "do I owe a notification" check.
#[test]
fn has_pending_is_whole_graph_not_model_scoped() {
    let (quiescent, after_unrelated_write) = on_main(|| {
        // The model's coalescer, in its own scope.
        let coalescer_scope = SignalScope::new();
        coalescer_scope.run(|| {
            let epoch = Signal::new(0_u64);
            let _e = guarded_effect({
                let epoch = epoch.clone();
                move || {
                    let _ = epoch.get();
                }
            });
            epoch.set(1);
        });
        // Drain everything so the graph is quiescent.
        SignalRuntime::flush();
        let quiescent = SignalRuntime::has_pending();

        // A COMPLETELY UNRELATED signal in a DIFFERENT scope. The model's
        // coalescer is untouched and owes nothing — yet writing here flips
        // the global has_pending() true.
        let other_scope = SignalScope::new();
        let after = other_scope.run(|| {
            let unrelated = Signal::new(0_i32);
            unrelated.set(7);
            SignalRuntime::has_pending()
        });

        // Keep scopes alive until both reads are taken; drop after.
        drop(other_scope);
        drop(coalescer_scope);

        (quiescent, after)
    });

    assert!(
        !quiescent,
        "after the coalescer is flushed the whole graph must be quiescent \
         (has_pending() == false)"
    );
    assert!(
        after_unrelated_write,
        "writing an UNRELATED signal in a DIFFERENT scope flips the global \
         has_pending() true (runtime.rs:198-206 ORs whole-graph state) — a \
         model author cannot use has_pending() as a per-coalescer \
         readiness check"
    );
}
