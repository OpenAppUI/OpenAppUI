//! DROP-REENTRANCY regression witnesses for effect/scope disposal.
//!
//! An effect closure may (transitively) OWN graph-reaching state — a
//! `SignalScope`, another `EffectHandle`, an `Animated` track's scope
//! (the NumberField §34 commit-engine shape: `root_effect` closures
//! hold an `Rc` whose LAST drop tears down a widget-owned
//! `SignalScope`). Pre-fix, both disposal sites dropped the removed
//! cell (and its user closure) INSIDE the live `graph.borrow_mut()`:
//!
//! - `dispose_computation` (graph.rs) — the `EffectHandle::drop` path,
//! - the inlined scope-sweep dispose (`SignalScope::drop`, scope.rs),
//!
//! so the nested `SignalScope::drop` → `graph().borrow()` panicked
//! with "RefCell already mutably borrowed". The fix stashes every
//! removed cell and drops it AFTER the borrow releases. These
//! witnesses drive BOTH paths with a closure whose drop tears down an
//! owned `SignalScope` (via an `Rc` last-drop, the production shape) —
//! RED (panic) pre-fix, green post-fix.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, guarded_root_effect, Signal, SignalScope};

use openapp_test_worker::on_main;

/// The production shape (§34 commit engine): a shared core whose LAST
/// `Rc` drop tears down an owned `SignalScope` (+ the signal cell it
/// owns). Held by an effect closure, that last drop runs wherever the
/// closure is freed — i.e. inside the disposal site under test.
struct ScopeOwningCore {
    /// A signal minted UNDER `scope` so the nested `SignalScope::drop`
    /// has a real cell to sweep (a graph re-borrow, not a no-op).
    #[allow(dead_code)]
    owned: Signal<f32>,
    #[allow(dead_code)]
    scope: SignalScope,
}

fn make_core() -> Rc<ScopeOwningCore> {
    let scope = SignalScope::new();
    let owned = scope.run(|| Signal::new(0.0_f32));
    Rc::new(ScopeOwningCore { owned, scope })
}

/// `EffectHandle::drop` → `dispose_computation`: freeing the closure
/// (the core's last `Rc`) must run OUTSIDE the graph borrow.
#[test]
fn effect_handle_drop_frees_scope_owning_closure_cleanly() {
    on_main(|| {
        let dep: Signal<i32> = Signal::new(1);
        let core = make_core();
        let handle = guarded_root_effect({
            let dep = dep.clone();
            move || {
                let _track = dep.get();
                let _keep_alive = &core; // closure owns the core's only Rc
            }
        });
        // Pre-fix: PANIC here ("RefCell already mutably borrowed") —
        // the closure (→ core → SignalScope) dropped inside
        // `dispose_computation`'s live borrow_mut.
        drop(handle);
        // Post-dispose the graph is consistent: writes to the old dep
        // flush without touching the disposed effect.
        dep.set(2);
        assert_eq!(dep.get(), 2);
    });
}

/// `SignalScope::drop`'s inlined sweep: a SCOPE-OWNED effect whose
/// closure owns another scope must likewise free outside the borrow.
#[test]
fn scope_sweep_frees_scope_owning_effect_closure_cleanly() {
    on_main(|| {
        let dep: Signal<i32> = Signal::new(1);
        let outer = SignalScope::new();
        let core = make_core();
        let ran = Rc::new(RefCell::new(0));
        let ran_in = Rc::clone(&ran);
        outer.run({
            let dep = dep.clone();
            move || {
                // Scope-owned (plain `effect`, not `root_effect`): swept by
                // `outer`'s drop below. The handle is deliberately leaked
                // into the scope (dropping it FIRST would route through the
                // other site) — `std::mem::forget` keeps the sweep as the
                // sole disposer.
                let h = guarded_effect(move || {
                    let _track = dep.get();
                    let _keep_alive = &core;
                    *ran_in.borrow_mut() += 1;
                });
                std::mem::forget(h);
            }
        });
        assert_eq!(*ran.borrow(), 1, "effect ran once at registration");
        // Pre-fix: PANIC here — the sweep dropped the closure (→ core →
        // nested SignalScope) inside its live borrow_mut.
        drop(outer);
        dep.set(2);
        assert_eq!(dep.get(), 2);
    });
}
