//! SPEC — Reentrancy & panic-safety — exhaustive — W-f.
//!
//! Property: a `derived` whose recompute body allocates a fresh
//! `Signal::new` (the default-scope slow path) and reads it does NOT
//! double-borrow the outer `RefCell<Option<SignalRuntime>>`, and the
//! derived's memoized output is correct across a dep change.
//!
//! This extends W5
//! (`harden_..._outer_refcell_reentry_isolated`), which covers re-entrant
//! `Signal::new` from inside an EFFECT body. Here the re-entry happens from
//! inside a DERIVED recompute body — the same outer-cell + default-scope
//! slow path, but driven through `write_derived_memoized` rather than the
//! effect path.
//!
//! # Mechanism witnessed
//!
//! `run_computation` (graph.rs:452+) clones the derived's recompute closure
//! `Rc` OUT of the graph borrow and drops the borrow before invoking it, so
//! the body runs with no graph borrow held. Inside the body, `Signal::new`
//! re-enters `with_runtime` (runtime.rs:838+, which holds the runtime behind
//! a `RefCell` and takes `borrow_mut` ONLY for lazy init) and, with no
//! explicit `SignalScope::run` envelope active during the flush, hits the
//! default-scope slow path (scope.rs `current_or_default_scope_key`). If the
//! outer cell were `borrow_mut`-held-across-closure, this nested
//! `with_runtime` would panic "already borrowed"; the witness pins that it
//! does NOT. The derived's own output write goes through
//! `write_derived_memoized` (signal.rs:469+) so memoization still holds.
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! Observables are all REAL state: an ordered `Rc<RefCell<Vec<i32>>>` spy
//! recording the freshly-allocated in-body signal's `peek()` value on each
//! recompute; a `catch_unwind` Ok around the dep-change flush (would be Err
//! if the nested `with_runtime` double-borrowed); and the derived's final
//! `peek()` value. No return value, bool, or proxy.
//!
//! # Classification expectation
//!
//! GREEN-coverage — the re-entry-safe outer-cell + default-scope slow path
//! already exists; this exhaustively pins it for a derived body. No src/
//! change required.
//!
//! # Harness
//!
//! Singleton-worker `on_main` harness; `--test-threads=1`; own binary.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// A derived recompute body that allocates a fresh signal (outer-cell
/// re-entry via the default-scope slow path) does not double-borrow, and the
/// derived memoizes correctly across a dep change.
#[test]
fn reentrant_signal_new_inside_derived_body_does_not_double_borrow() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let dep = Signal::new(1_i32);

            // Ordered spy: the peeked value of the in-body freshly-allocated
            // signal, recorded on each recompute. Routes through the
            // re-entered runtime.
            let spy: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

            let dep_d = dep.clone();
            let spy_d = Rc::clone(&spy);
            let d = derived(move || {
                let v = dep_d.get();
                // RE-ENTRY: allocate a brand-new signal from inside the
                // derived recompute body, which is itself running inside
                // flush()'s with_runtime. No explicit scope is active during
                // the flush, so this hits the default-scope slow path.
                let fresh = Signal::new(v * 10);
                // PEEK-IN-SCOPE-OK: snapshots a freshly-allocated signal inside a reentrant derived-body test; no subscription intended
                let observed = fresh.peek();
                spy_d.borrow_mut().push(observed);
                // The derived's output is a pure function of dep — memoizes.
                v * 10
            });

            // `derived` runs the body TWICE at registration by design
            // (derived.rs:57-65,115): once untracked to capture the initial
            // value, once tracked to record the dep set. Each run allocates a
            // fresh in-body signal (peek==10), so the spy carries [10, 10].
            assert_eq!(d.peek(), 10, "derived initial value (dep==1 → 10)");
            assert_eq!(
                *spy.borrow(),
                vec![10, 10],
                "registration runs the body twice (untracked + tracked, \
                 derived.rs:65,115); each allocates a fresh in-body signal \
                 (peek==10) via the re-entered runtime"
            );

            // Change the dep and flush — the body re-enters again (dep==4 →
            // fresh==40). The nested Signal::new must not double-borrow.
            dep.set(4);
            let flush = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(
                flush.is_ok(),
                "flush() must not panic — the in-body Signal::new from a \
                 derived recompute must not double-borrow the outer RefCell"
            );

            // LOAD-BEARING: the derived recomputed to 40, and the in-body
            // fresh-signal allocation happened again (spy appends 40). The
            // flush-time recompute runs the body ONCE (unlike registration's
            // two runs), so the spy is now [10, 10, 40].
            assert_eq!(d.peek(), 40, "derived recomputed to 40 (dep==4 → 40)");
            assert_eq!(
                *spy.borrow(),
                vec![10, 10, 40],
                "the recompute's in-body Signal::new (peek==40) landed via the \
                 re-entered runtime — real cell reads, no double-borrow"
            );

            // Memoization check: setting dep to the SAME value still enqueues
            // the dep write, but the derived's output is unchanged. A no-op
            // flush after a true no-op write must keep the output at 40.
            dep.set(4);
            SignalRuntime::flush();
            assert_eq!(
                d.peek(),
                40,
                "derived output stable across an equal-value dep write"
            );
        });
    });
}
