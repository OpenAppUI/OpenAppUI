//! SPEC — Reentrancy & panic-safety — exhaustive — W-e.
//!
//! Property: an `EffectHandle` (and a `SignalScope`) held as a LOCAL in a
//! stack frame that PANICS gets its `Drop` run during the unwind. The
//! `runtime_is_alive()`-guarded Drop paths (effect.rs:101, scope.rs:95)
//! execute cleanly — they dispose the computation / scope and leave the
//! graph quiescent: no leaked dirty computation, no orphaned subscriber, and
//! the disposed effect does NOT re-run on a later flush.
//!
//! This is a NEW angle distinct from W7
//! (`harden_scope-lifecycle_run_pops_scope_stack_on_panic`), which witnesses
//! the SCOPE-STACK pop on panic. Here the witness is `Drop`-on-unwind for
//! USER-OWNED handles (`EffectHandle` / `SignalScope`), exercising the
//! disposal path during an active unwind.
//!
//! # Mechanism witnessed
//!
//! When a panic unwinds a frame, Rust runs `Drop` for every live local in
//! that frame in reverse declaration order. `EffectHandle::drop`
//! (effect.rs:96-109) — if `runtime_is_alive()` — calls
//! `dispose_computation`, unsubscribing the effect's tracked deps and
//! removing it from the slotmap. `SignalScope::drop` (scope.rs:90+) sweeps
//! the scope's signals + computations. Because these run on the unwind path,
//! a panicking frame that owned an effect must leave the runtime with that
//! effect fully disposed.
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! After catching the panic we install a FRESH effect with its own ordered
//! `Rc<RefCell<Vec<&str>>>` spy and drive a `set` + `flush`. We assert
//! (a) the fresh effect coalesces correctly (proves the runtime is usable),
//! and (b) the dropped-during-unwind effect's marker NEVER appears again
//! (proves it was disposed, not merely orphaned). Real ordered Vec — no
//! return value, bool, or proxy.
//!
//! # Classification expectation
//!
//! GREEN-coverage — the guarded Drop paths already exist; this exhaustively
//! pins their behavior during an active unwind. No src/ change required.
//!
//! # Harness
//!
//! Singleton-worker `on_main` harness; `--test-threads=1`; own binary.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// An `EffectHandle` (and `SignalScope`) dropped while a panic unwinds the
/// owning frame disposes cleanly and leaves the graph quiescent.
#[test]
fn effect_handle_dropped_during_unwind_disposes_cleanly() {
    on_main(|| {
        // The OUTER scope lives for the whole test (signals created here
        // survive the inner panicking frame).
        let outer = SignalScope::new();
        outer.run(|| {
            let dep = Signal::new(0_i32);

            // Spy shared with the effect created INSIDE the panicking frame.
            // If that effect survives disposal, it would push again on a
            // later flush.
            let spy: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

            // Run a frame that creates an EffectHandle (and a nested scope)
            // as LOCALS, then panics. The unwind must run their Drop impls.
            let dep_for_frame = dep.clone();
            let spy_for_frame = Rc::clone(&spy);
            let frame = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                // Nested scope local — its Drop must run on unwind.
                let inner = SignalScope::new();
                // EffectHandle local — its Drop must run on unwind, disposing
                // the effect. The effect subscribes to `dep`.
                let spy_e = Rc::clone(&spy_for_frame);
                let _handle = guarded_effect(move || {
                    let _ = dep_for_frame.get();
                    spy_e.borrow_mut().push("doomed");
                });
                // The effect ran once at install → spy has one "doomed".
                // Now panic while `_handle` and `inner` are live locals.
                let _keep_inner_alive = &inner;
                panic!("intentional panic with live EffectHandle + scope locals (W-e)");
            }));
            assert!(frame.is_err(), "the frame must panic and unwind");

            // The doomed effect ran exactly once (its install run) before the
            // panic; its Drop ran during the unwind.
            assert_eq!(
                *spy.borrow(),
                vec!["doomed"],
                "the doomed effect ran once at install, before the panic"
            );

            // QUIESCENCE PROBE: write `dep` and flush. If the doomed effect
            // were merely orphaned (not disposed), it would re-run here and
            // push a second "doomed". A clean disposal means it does NOT.
            spy.borrow_mut().clear();
            dep.set(5);
            let flush1 = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(
                flush1.is_ok(),
                "flush after the unwind must be clean (no orphaned subscriber)"
            );
            assert!(
                spy.borrow().is_empty(),
                "LOAD-BEARING: the effect dropped during the unwind must be \
                 DISPOSED — writing its old dep + flushing must NOT re-run it. \
                 A leftover \"doomed\" here means EffectHandle::drop did not \
                 run on the unwind path. Spy: {:?}",
                spy.borrow()
            );

            // LIVENESS: a FRESH effect installed after the unwind subscribes
            // to `dep` and coalesces correctly — proves the runtime is fully
            // usable and the dep's subscriber list is coherent (the doomed
            // effect was unsubscribed).
            let fresh_spy: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let dep_fresh = dep.clone();
            let fresh_for_effect = Rc::clone(&fresh_spy);
            let _fresh = guarded_effect(move || {
                let v = dep_fresh.get();
                fresh_for_effect.borrow_mut().push(v);
            });
            // Install run observed dep==5.
            assert_eq!(*fresh_spy.borrow(), vec![5], "fresh effect install run");
            dep.set(8);
            SignalRuntime::flush();
            assert_eq!(
                *fresh_spy.borrow(),
                vec![5, 8],
                "LIVENESS: fresh effect re-ran on the dep write — the runtime \
                 is coherent after teardown-during-unwind"
            );
        });
    });
}
