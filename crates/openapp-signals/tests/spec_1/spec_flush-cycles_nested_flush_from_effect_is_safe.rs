//! SPEC — Flush, coalescing & cycles (exhaustive) — W-F1.
//!
//! **Gap closed (nested/reentrant flush — safe case).** No floor witness
//! drives a `flush()` from INSIDE a flushed closure. This pins that a
//! reentrant flush is RefCell-safe and leaves the runtime usable.
//!
//! **Property.** An effect body that itself calls
//! `SignalRuntime::flush()` (a reentrant flush invoked from inside the
//! outer flush) does NOT deadlock and does NOT double-borrow the graph
//! `RefCell`; afterwards the runtime stays usable — a subsequent
//! unrelated write + flush fires its effect exactly once.
//!
//! **Why this is RefCell-safe (mechanism).** `flush_graph` never holds
//! the graph borrow across `run_computation` — it takes short-lived
//! `borrow_mut` blocks (graph.rs:338-447) — and `run_computation` clones
//! the closure `Rc` OUT of the borrow before invoking it
//! (graph.rs:529-532). So a reentrant `flush()` from within the effect
//! body acquires fresh, non-conflicting borrows.
//!
//! **Subtle hazard SURFACED (not fixed).** The nested flush resets ALL
//! `iter_count`s to 0 (graph.rs:339-341); a nested flush inside a CYCLIC
//! flush could mask the outer cap. This witness pins only the SAFE
//! (non-cyclic) nested case. If it ever RED-panics on a double-borrow,
//! that is a real reentrancy regression to SURFACE — per HARD RULE 1 the
//! author/verify phases do NOT patch src/.
//!
//! **Band-aid-immunity (AP#15).** Two observables:
//!   - `reached_past_nested : Rc<Cell<bool>>` the effect sets AFTER the
//!     inner `flush()` returns (proves the nested call did not panic /
//!     hang — it returned and control continued),
//!   - `post_runs : Rc<RefCell<Vec<i32>>>` from a FRESH unrelated effect
//!     installed after the nested-flush effect — we assert it fired
//!     exactly once observing the written value (proves the runtime is
//!     still usable).
//! Real Cell + ordered Vec, not a return value.
//!
//! **Classification.** GREEN-coverage (watch-for-RED). A double-borrow
//! panic here would be a genuine reentrancy regression.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W-F1 — an effect that calls `flush()` internally is reentrancy-safe;
/// the runtime stays usable afterward.
#[test]
fn nested_flush_from_effect_is_safe() {
    let (reached_past_nested, post_runs) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let trigger = Signal::new(0_i32);

            let reached: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let reached_spy = Rc::clone(&reached);

            let _nested = guarded_effect({
                let trigger = trigger.clone();
                move || {
                    // Subscribe to `trigger` so this effect re-runs on its write.
                    let _ = trigger.get();
                    // Reentrant flush from inside the outer flush. Must not
                    // deadlock or double-borrow.
                    SignalRuntime::flush();
                    // Reached only if the nested flush returned normally.
                    reached_spy.set(true);
                }
            });

            // Clear the install-time `reached` (the registration run also
            // calls the nested flush).
            reached.set(false);

            // Drive the outer flush — the effect re-runs, calls flush()
            // reentrantly, and sets `reached`.
            trigger.set(1);
            SignalRuntime::flush();

            let reached_after = reached.get();

            // The runtime must still be usable: a FRESH unrelated effect
            // fires exactly once on a write + flush.
            let other = Signal::new(0_i32);
            let post: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let post_spy = Rc::clone(&post);
            let _other_eff = guarded_effect({
                let other = other.clone();
                move || {
                    post_spy.borrow_mut().push(other.get());
                }
            });
            post.borrow_mut().clear(); // drop registration run

            other.set(99);
            SignalRuntime::flush();

            let post_snapshot = post.borrow().clone();
            (reached_after, post_snapshot)
        })
    });

    assert!(
        reached_past_nested,
        "W-F1 (LOAD-BEARING): the effect MUST reach past its reentrant \
         `flush()` call — the nested flush returned normally (no \
         deadlock, no double-borrow panic)."
    );
    assert_eq!(
        post_runs,
        vec![99],
        "W-F1 (LOAD-BEARING): after a nested flush, the runtime MUST stay \
         usable — a fresh unrelated effect fires exactly once observing \
         the written value. Observed {post_runs:?}."
    );
}
