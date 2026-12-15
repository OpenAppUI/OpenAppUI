//! HARDEN — Reentrancy & panic-safety — W5.
//!
//! Property (G6): the outer `RefCell<Option<SignalRuntime>>` re-entry
//! (runtime.rs:838-850) tolerates nested `with_runtime` calls — an effect
//! closure that itself drives a path which re-takes the outer borrow does
//! NOT panic with "already borrowed". This is an ISOLATED witness so a
//! regression of the outer-cell shape to a `borrow_mut`-held-across-closure
//! flips exactly this test RED.
//!
//! # Mechanism witnessed
//!
//! `with_runtime` (runtime.rs:838-850) holds the runtime behind a `RefCell`
//! and takes `borrow_mut` ONLY to lazily initialize the slot; every
//! subsequent call uses `borrow()` and is reentrant-safe. The effect body
//! below, running inside `flush()` (which is already inside one
//! `with_runtime`), calls:
//!   - `Signal::new(0)` → `current_or_default_scope_key`
//!     (scope.rs:179-191) → re-enters `with_runtime` AND, since the effect
//!     body runs outside any explicit `SignalScope::run`, hits the
//!     `default_scope()` slow path (runtime.rs:122-133) which takes its own
//!     graph borrow; and
//!   - `sibling.set(...)` → re-enters `with_runtime` + a graph `borrow_mut`.
//!
//! If the outer cell were `borrow_mut`-across-closure, the nested
//! `with_runtime` would panic `already borrowed`. The witness pins that it
//! does NOT.
//!
//! Note: the effect body runs WITHOUT an active `SignalScope::run` envelope
//! (the scope-stack push from `scope.run` only spans the synchronous call,
//! not the later flush), so the in-body `Signal::new` deliberately exercises
//! the default-scope slow path — the harder re-entry case.
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! The observable is an ordered `Rc<RefCell<Vec<i32>>>` the effect pushes
//! into: it records the value PEEKED back out of the freshly-allocated
//! in-body signal AND the sibling's value after the in-body `set`. Both are
//! real cell reads through the re-entered runtime — if the nested
//! `with_runtime` panicked, the flush would unwind and the Vec would be
//! empty / the assertion on its contents would fail.
//!
//! # Classification expectation
//!
//! GREEN — the current outer-cell shape is reentrant.
//!
//! # Harness
//!
//! Singleton-worker `on_main` harness; `--test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// An effect closure that allocates a fresh signal (outer-cell re-entry via
/// the default-scope slow path) and writes a sibling does not double-borrow
/// the outer `RefCell<Option<SignalRuntime>>`.
#[test]
fn outer_refcell_reentry_inside_effect_does_not_double_borrow() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let trigger = Signal::new(0_i32);
            let sibling = Signal::new(100_i32);

            // Ordered spy: records (a) the peeked value of an in-body
            // freshly-allocated signal, then (b) the sibling value after an
            // in-body set. Both reads route through the re-entered runtime.
            let spy: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

            let trigger_eff = trigger.clone();
            let sibling_eff = sibling.clone();
            let spy_for_effect = Rc::clone(&spy);
            let _e = guarded_effect(move || {
                // Subscribe to trigger so a trigger.set() re-runs us.
                let t = trigger_eff.get();

                // RE-ENTRY 1: allocate a brand-new signal from inside the
                // effect body, which is itself running inside flush()'s
                // with_runtime. No explicit scope is active here, so this
                // hits the default-scope slow path (runtime.rs:122-133).
                let fresh = Signal::new(7_i32 + t);
                // PEEK-IN-SCOPE-OK: snapshots a freshly-allocated signal's value inside a reentrancy test; no subscription intended
                let observed_fresh = fresh.peek();

                // RE-ENTRY 2: write a sibling signal from inside the body.
                sibling_eff.set(200 + t);
                // PEEK-IN-SCOPE-OK: snapshots the sibling's just-written value inside a reentrancy test; no subscription intended
                let observed_sibling = sibling_eff.peek();

                spy_for_effect.borrow_mut().push(observed_fresh);
                spy_for_effect.borrow_mut().push(observed_sibling);
            });

            // Install run (trigger==0): fresh==7, sibling set to 200.
            assert_eq!(
                *spy.borrow(),
                vec![7, 200],
                "install-time effect run: in-body Signal::new + sibling.set \
                 re-entered the runtime cleanly"
            );

            // Drive a re-run via trigger.set + flush. The effect body
            // re-enters again (fresh==8, sibling set to 201).
            trigger.set(1);
            let flush = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(
                flush.is_ok(),
                "flush() must not panic — nested with_runtime from the effect \
                 body must not double-borrow the outer RefCell"
            );

            // LOAD-BEARING: the ordered spy now carries the re-run's reads.
            assert_eq!(
                *spy.borrow(),
                vec![7, 200, 8, 201],
                "the re-run's in-body Signal::new (8) + sibling.set→peek (201) \
                 landed via the re-entered runtime — real cell reads, no \
                 double-borrow"
            );

            // Confirm the sibling's actual cell reflects the last in-body
            // write — independent corroboration the re-entered set committed.
            assert_eq!(
                sibling.peek(),
                201,
                "sibling cell reflects the in-body set from the re-run"
            );
        });
    });
}
