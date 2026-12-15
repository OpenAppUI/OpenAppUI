//! HARDENING WITNESS W9 — dropping the scope that owns an effect's
//! DEPENDENCY signal leaves the runtime coherent: the next
//! `SignalRuntime::flush()` does NOT panic, and the effect does NOT re-run
//! on the disposed dependency.
//!
//! RE-BLESSED for P5.3-02 (D1): effects are **scope-owned by default** now —
//! `effect()` registers its comp_key into the active scope and
//! `SignalScope::drop` sweeps `ComputationKind::Effect` (no longer
//! Derived-only). The contract this witness pins is UNCHANGED and stays
//! GREEN under the new default, because this test exercises the orthogonal
//! "dangling DEPENDENCY" axis, not the effect's OWN scope: the effect is
//! created at top level (no explicit scope active at the `effect(...)`
//! call), so it lands in the never-disposed thread-local default/root scope
//! and is NOT swept here. What this test drops is the DEPENDENCY signal's
//! scope. When that scope drops, `SignalScope::drop` removes each owned
//! signal cell and retains-OUT the dep from every subscribing computation
//! (`comp.deps.retain(|s| *s != sig_key)`). The contract a model author
//! relies on: the still-live effect is now inert w.r.t. the disposed dep,
//! and `flush()` is safe.
//!
//! (The effect's OWN scope-owned-default disposal + the `root_effect()`
//! escape hatch + the early-dispose idempotency are pinned by the sibling
//! `harden_scope-lifecycle_effect_scope_owned_default_and_root_escape.rs`.)
//!
//! BAND-AID-IMMUNITY (AP#15): the observable is an ORDERED `Vec<i32>` the
//! effect pushes into (via `Rc<RefCell<Vec<i32>>>`). The effect pushes its
//! current dep-value on every run.
//!   * After registration the log is exactly `[1]` (the one registration
//!     run).
//!   * After `drop(scope)` + `flush()` the log is UNCHANGED (`[1]`) — the
//!     effect did NOT re-run.
//!   * `catch_unwind(flush)` is `Ok` — no panic.
//! A `Vec` the subscriber mutates is a real observable, not a bool/return.
//!
//! Single-worker harness mirrors `tests/auto_scope.rs`. Run with
//! `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn effect_survives_dep_scope_drop_and_flush_is_safe() {
    on_main(|| {
        // The dependency signal is owned by an explicit, droppable scope.
        let scope = SignalScope::new();
        let dep = scope.run(|| Signal::new(1_i32));

        // Ordered log the effect mutates — the band-aid-immune observable.
        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in_effect = Rc::clone(&log);

        // Create the effect at TOP LEVEL (no `scope`-active context here —
        // `dep`'s scope was only active inside `scope.run(...)` above). So
        // this effect is homed in the never-disposed default/root scope and
        // is NOT swept by dropping `dep`'s scope below; only its DEPENDENCY
        // (`dep`) is scope-bound. It reads `dep` via `.get()`, so `dep`
        // becomes a tracked dependency.
        let _handle = guarded_effect(move || {
            let v = dep.get();
            log_in_effect.borrow_mut().push(v);
        });

        // The registration run pushed exactly the initial dep value.
        assert_eq!(
            *log.borrow(),
            vec![1],
            "effect runs once at registration, logging the initial dep value"
        );

        // Sanity: a flush with no writes does not re-run the effect.
        SignalRuntime::flush();
        assert_eq!(
            *log.borrow(),
            vec![1],
            "no-op flush (no writes) must not re-run the effect"
        );

        // Drop the scope that owns the dependency. `SignalScope::drop`
        // removes the signal cell AND retains-out the dep from the effect's
        // computation (the `comp.deps.retain(|s| *s != sig_key)` loop in
        // `SignalScope::drop`). The effect handle is still alive (and the
        // effect itself lives in the default scope, untouched), but its dep
        // is gone.
        drop(scope);

        // THE WITNESS: flush after the dep's scope is gone must NOT panic.
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let flush_result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush));
        std::panic::set_hook(prev_hook);

        assert!(
            flush_result.is_ok(),
            "flush() after the effect's dependency scope was dropped must \
             NOT panic — the dep was retained-out of the computation \
             (scope.rs:128-132), leaving the runtime coherent"
        );

        // AND the effect did NOT re-run on the disposed dep: the ordered
        // log is unchanged.
        assert_eq!(
            *log.borrow(),
            vec![1],
            "the effect must NOT re-run after its dependency's scope was \
             dropped — the disposed dep is no longer a live subscription, \
             so flush has nothing to fire (log unchanged from [1])"
        );

        // Keep the handle alive until the end so the effect isn't disposed
        // before the assertions above (its Drop would unsubscribe).
        drop(_handle);
    });
}
