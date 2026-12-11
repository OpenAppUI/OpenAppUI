//! HARDEN — Flush, coalescing & dependency cycles — Witness W1.
//!
//! **GAP-A (H2): true coalescing is unpinned.** No existing test issues N
//! writes to one signal *before* a single `flush()`. The diamond /
//! effect-dependency tests all flush between writes, so they exercise
//! one-write-per-flush, never the pre-flush coalescing the emergent
//! mechanism provides.
//!
//! **Property pinned.** N (=50) `s.set(i)` calls on ONE signal before a
//! single `SignalRuntime::flush()` produce exactly ONE dependent-effect
//! run, and that run observes the LAST value (49).
//!
//! **Mechanism (file:line, verified against real source).**
//! - `Graph::enqueue_write` (`graph.rs:213-217`) pushes the signal onto
//!   `dirty_signals` only `if !self.signals[sig].dirty` — idempotent, so
//!   50 writes leave ONE dirty-queue entry.
//! - `SignalRuntime::flush` (`runtime.rs:149`) drains that queue ONCE;
//!   the subscribed effect re-runs once.
//!
//! **Band-aid-immunity (AP#15).** The observable is an ordered
//! `Rc<RefCell<Vec<i32>>>` the effect pushes `s.get()` into — a real
//! observed-value sequence, never a return value / bool / `has_pending`
//! proxy. `vec.len() == 1` pins coalescing; `vec.last() == Some(&49)`
//! pins last-write-wins.
//!
//! **Harness.** The process-global thread-affinity `OnceLock<ThreadId>`
//! (`runtime.rs:44`) + the `thread_local!` runtime (`runtime.rs:826`)
//! require single-threaded execution. We mirror the in-crate singleton-
//! worker harness verbatim (`runtime.rs:869-916`) and recommend
//! `-- --test-threads=1` as belt-and-braces.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W1 — N pre-flush writes to one signal coalesce into ONE effect run
/// observing the LAST value.
#[test]
fn coalesce_n_writes_into_one_notify_observing_last_value() {
    on_main(|| {
        let scope = SignalScope::new();
        // Collect the observable OUT of the scope.run boundary so we can
        // assert after disposal-free teardown.
        let observed: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let observed_out = Rc::clone(&observed);

        scope.run(|| {
            let s = Signal::new(0_i32);

            let spy = Rc::clone(&observed);
            let _eff = guarded_effect({
                let s = s.clone();
                move || {
                    // `get()` subscribes the effect to `s`; the pushed value
                    // is the REAL observable.
                    let v = s.get();
                    spy.borrow_mut().push(v);
                }
            });

            // The registration run already pushed one entry (value 0).
            // Reset so we count only flush-driven re-runs.
            observed.borrow_mut().clear();

            // 50 writes with NO intervening flush. Idempotent enqueue
            // (graph.rs:214-217) keeps `s` on the dirty queue exactly
            // once.
            for i in 0..50_i32 {
                s.set(i);
            }

            // ONE flush drains the (single) dirty-queue entry.
            SignalRuntime::flush();
        });

        let seq = observed_out.borrow();
        // Coalescing: exactly ONE effect run despite 50 writes.
        assert_eq!(
            seq.len(),
            1,
            "W1 coalescing (LOAD-BEARING): 50 pre-flush writes to one \
             signal MUST collapse to ONE dependent-effect run after a \
             single flush(). Observed run sequence: {:?}. A regression \
             that made `enqueue_write` push unconditionally (dropping the \
             `if !dirty` gate at graph.rs:214) would fire the effect once \
             per write here.",
            *seq
        );
        // Last-write-wins: the single run observed the final value.
        assert_eq!(
            seq.last(),
            Some(&49_i32),
            "W1 last-write-wins (LOAD-BEARING): the coalesced effect run \
             MUST observe the FINAL written value (49), not an \
             intermediate. Observed: {:?}.",
            *seq
        );
    });
}
