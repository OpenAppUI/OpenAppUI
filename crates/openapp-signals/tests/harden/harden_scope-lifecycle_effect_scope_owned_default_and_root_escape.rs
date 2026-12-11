//! BEHAVIORAL WITNESS (P5.3-02, D1) — effects are **scope-owned by
//! default** + `root_effect()` is the explicit escape hatch + early
//! `EffectHandle` dispose composes idempotently with the scope sweep.
//!
//! This is the unit-layer proof co-located with the mechanism (the widget-
//! layer integration proof is the SA32 no-leak `effect_count()` column in
//! p5-3-05). It pins the inverted SHIPPED semantic of D1:
//!
//!   1. **Default scope-owned dispose.** An `effect()` created inside a
//!      droppable `SignalScope` whose handle is dropped immediately (so ONLY
//!      the scope owns it) is disposed when that scope drops — `effect_count()`
//!      returns to baseline AND the effect ceases to fire across a subsequent
//!      dep-write + `flush()`.
//!   2. **Early-dispose idempotency.** Dropping the `EffectHandle` EARLY
//!      (before the scope) then dropping the scope is a clean no-op — NO
//!      panic, `effect_count()` at baseline (the sweep skips the already-
//!      removed, versioned-SlotMap key — no double-free).
//!   3. **`root_effect()` escape hatch.** A `root_effect()` created inside a
//!      droppable `SignalScope` SURVIVES that scope's drop — `effect_count()`
//!      did NOT drop for it AND the effect STILL fires on a subsequent
//!      dep-write + `flush()` — because it is homed in the never-disposed
//!      root/default scope.
//!
//! BAND-AID-IMMUNITY (AP#15): the observable is the REAL per-kind CELL count
//! `SignalRuntime::effect_count()` (NOT a return value / bool / edge count),
//! PLUS an ordered `Rc<RefCell<Vec<i32>>>` log each effect pushes into — so
//! "disposed" is proven by BOTH the count dropping AND the effect ceasing to
//! fire, and "survives" by BOTH the count holding AND the effect continuing
//! to fire. The flush is pumped after every relevant transition.
//!
//! AP#18 revert-replay (recorded, not run here): reverting the scope.rs
//! sweep-extension (restore the Derived-only filter) re-REDs assertion 1
//! (`effect_count()` does NOT return to baseline after the scope drops);
//! reverting `root_effect()` breaks its presence (compile/absent).
//!
//! Single-worker harness mirrors the sibling
//! `harden_scope-lifecycle_effect_outlives_dep_scope_flush_safe.rs`. Run with
//! `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, guarded_root_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// Assertion 1 — DEFAULT scope-owned dispose: an `effect()` created inside a
/// droppable scope, with its handle dropped immediately, is disposed when
/// the scope drops (count returns to baseline AND it stops firing).
#[test]
fn effect_is_scope_owned_by_default_and_swept_on_scope_drop() {
    on_main(|| {
        let baseline = SignalRuntime::effect_count();

        // A dep signal that survives across the scope drop (lives in the
        // default scope — created outside any explicit scope here so the
        // scope drop below cannot also dispose it).
        let dep = Signal::new(0_i32);

        // Ordered log the effect mutates — the band-aid-immune co-observable.
        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

        let scope = SignalScope::new();
        {
            let log_in_effect = Rc::clone(&log);
            // Create the effect INSIDE the scope and `mem::forget` its handle
            // so ONLY the scope owns it. (Dropping the handle would EAGERLY
            // dispose via `EffectHandle::drop`, which would prove nothing about
            // scope ownership; forgetting the handle leaves the SCOPE as the
            // sole disposer — exactly the leak-by-default-handle case the
            // scope sweep must catch.)
            scope.run({
                let dep = dep.clone();
                move || {
                    let h = guarded_effect(move || {
                        log_in_effect.borrow_mut().push(dep.get());
                    });
                    std::mem::forget(h);
                }
            });
        }

        // While the scope is live the effect cell exists (+1) and it ran once
        // at registration.
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline + 1,
            "a scope-owned effect adds exactly one Effect cell while its scope is live"
        );
        assert_eq!(
            *log.borrow(),
            vec![0],
            "the effect runs once at registration, logging the initial dep value"
        );

        // Drop the scope. Under scope-owned-by-default, `SignalScope::drop`
        // sweeps the Effect cell.
        drop(scope);

        // (a) the CELL count is back to baseline — the real per-kind count,
        // not an edge count.
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline,
            "dropping the owning scope must dispose the scope-owned effect \
             (effect_count() returns to baseline)"
        );

        // (b) the effect ceased to fire: a dep write + flush does NOT grow the
        // log (the swept effect is no longer subscribed).
        dep.set(1);
        SignalRuntime::flush();
        assert_eq!(
            *log.borrow(),
            vec![0],
            "the swept effect must not re-run after its scope dropped \
             (ordered log unchanged from [0])"
        );
    });
}

/// Assertion 2 — early-dispose idempotency: drop the `EffectHandle` EARLY,
/// then drop the scope — clean no-op, no panic, count at baseline.
#[test]
fn early_handle_dispose_then_scope_drop_is_idempotent_no_double_free() {
    on_main(|| {
        let baseline = SignalRuntime::effect_count();

        let dep = Signal::new(0_i32);
        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

        let scope = SignalScope::new();
        let handle = {
            let log_in_effect = Rc::clone(&log);
            scope.run({
                let dep = dep.clone();
                move || {
                    guarded_effect(move || {
                        log_in_effect.borrow_mut().push(dep.get());
                    })
                }
            })
        };

        assert_eq!(
            SignalRuntime::effect_count(),
            baseline + 1,
            "scope-owned effect present while live"
        );

        // EARLY dispose via the handle — removes the comp_key from the graph.
        drop(handle);
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline,
            "early handle drop disposes the effect immediately"
        );

        // Now drop the scope. Its `computations` list STILL holds the (now
        // stale) comp_key — the sweep MUST skip it (get-then-remove yields
        // None) rather than panic / double-free.
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let drop_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            drop(scope);
        }));
        std::panic::set_hook(prev_hook);

        assert!(
            drop_result.is_ok(),
            "dropping the scope after the effect's handle was already dropped \
             must NOT panic — the sweep skips the already-removed \
             (versioned-SlotMap) key (no double-free)"
        );
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline,
            "effect_count() stays at baseline after the idempotent scope sweep"
        );

        // And nothing fires post-teardown.
        dep.set(7);
        SignalRuntime::flush();
        assert_eq!(
            *log.borrow(),
            vec![0],
            "the early-disposed effect does not re-run on a later dep write"
        );
    });
}

/// Assertion 3 — `root_effect()` escape hatch: created inside a droppable
/// scope, SURVIVES that scope's drop (count holds AND it keeps firing).
#[test]
fn root_effect_survives_enclosing_scope_drop() {
    on_main(|| {
        let baseline = SignalRuntime::effect_count();

        let dep = Signal::new(0_i32);
        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

        let scope = SignalScope::new();
        let handle = {
            let log_in_effect = Rc::clone(&log);
            // root_effect INSIDE an active scope — but homed in the
            // never-disposed root/default scope, NOT `scope`.
            scope.run({
                let dep = dep.clone();
                move || {
                    guarded_root_effect(move || {
                        log_in_effect.borrow_mut().push(dep.get());
                    })
                }
            })
        };

        assert_eq!(
            SignalRuntime::effect_count(),
            baseline + 1,
            "root_effect adds one Effect cell"
        );
        assert_eq!(
            *log.borrow(),
            vec![0],
            "root_effect runs once at registration"
        );

        // Drop the enclosing scope — the root_effect MUST survive.
        drop(scope);
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline + 1,
            "root_effect() is NOT swept by dropping the enclosing scope \
             (it lives in the never-disposed root/default scope)"
        );

        // It STILL fires on a subsequent dep write + flush.
        dep.set(1);
        SignalRuntime::flush();
        assert_eq!(
            *log.borrow(),
            vec![0, 1],
            "root_effect() keeps firing after the enclosing scope dropped"
        );

        // Explicit early dispose via the handle still works (and brings the
        // count back to baseline) — root_effect's handle is honored.
        drop(handle);
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline,
            "dropping the root_effect's EffectHandle disposes it explicitly"
        );
        // No further firing after explicit dispose.
        dep.set(2);
        SignalRuntime::flush();
        assert_eq!(
            *log.borrow(),
            vec![0, 1],
            "the explicitly-disposed root_effect does not re-run"
        );
    });
}
