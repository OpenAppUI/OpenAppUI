//! W3b (SD-2 — FIXED, GREEN witness) — Model-facing integration contract:
//! dropping a `SignalScope` that owns a DIRTY `derived` now tears down
//! quiescently — no leak, no flush panic.
//!
//! This was discovered while authoring the model-facing contract suite.
//! The model-facing scenario is concrete and common:
//!
//!   1. A model owns a `SignalScope` containing a `derived` (e.g. a
//!      memoized projection of model state).
//!   2. The model mutates a dependency of that derived (a `Signal::set`)
//!      WITHOUT a `flush()` in between — i.e. mid-frame, before the host
//!      pumps the next flush.
//!   3. The model is freed: `drop(scope)`.
//!   4. The host pumps the next `SignalRuntime::flush()`.
//!
//! Pre-fix, step 4 PANICKED (`Signal::get` on a signal whose owning scope
//! was already dropped) because `SignalScope::drop` removed the scope's
//! owned SIGNALS but did NOT dispose the COMPUTATIONS registered while the
//! scope was active, nor clear their dirty bits or drain `dirty_signals`. A
//! `derived` registered inside the scope (returned as a bare `Signal<T>`,
//! with no disposal handle — unlike `effect`'s `EffectHandle`) survived the
//! scope as an ORPHANED dirty computation, and the next `flush_graph`
//! re-ran it against removed cells.
//!
//! B3 fix (applied): `SignalScope::drop` now sweeps the scope's owned
//! `Derived`-kind computations (recorded in `ScopeCell.computations` by the
//! `derived.rs` registration) — disposing each (removing the comp cell +
//! unsubscribing its deps) — and scrubs `dirty_signals` of the removed
//! signal keys. The result is a quiescent graph: `has_pending()` is false
//! and the next flush is a clean no-op. Effects stay user-owned via
//! `EffectHandle` and are NOT swept (so an effect outliving a dropped DEP
//! scope still flushes safely).
//!
//! TWO observables, both band-aid-immune, both now GREEN in debug AND
//! release:
//!   - `has_pending() == false` after `drop(scope)` — quiescent teardown
//!     (the orphaned dirty derived was disposed + its dirty signal scrubbed).
//!   - the subsequent `flush()` does NOT panic (checked via `catch_unwind`)
//!     — no orphaned recompute against a removed cell.
//!
//! Classification: REAL_BUG_FIX (B3 / SD-2). This test PINS the fixed
//! (quiescent) teardown contract.
//!
//! Harness: singleton `on_main` worker; the catch_unwind runs INSIDE the
//! worker (mirrors runtime.rs:1121-1135). Run with `-- --test-threads=1`.
//!
//! Isolation note: every assertion is taken on state THIS test created, so
//! it does not depend on a clean starting graph; the trailing
//! `catch_unwind(flush)` doubles as a residue drain.

use openapp_signals::{derived, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// SD-2 FIXED: dropping a scope that owns a DIRTY derived now tears down
/// quiescently — `has_pending() == false` and the next flush does not panic
/// (in BOTH debug and release).
#[test]
fn scope_drop_with_dirty_derived_is_quiescent_and_flush_safe() {
    let (pending_after_drop, flush_panicked) = on_main(|| {
        // Model owns a scope with a derived projection of its state.
        {
            let scope = SignalScope::new();
            scope.run(|| {
                let model = Signal::new(1_i32);
                // `derived` returns a bare Signal — NO disposal handle; the
                // scope-drop sweep is its only disposal path.
                let _projection = derived({
                    let model = model.clone();
                    move || model.get() * 2
                });
                // Mutate a dependency of the derived WITHOUT flushing.
                // This marks the derived's computation dirty.
                model.set(5);
                // Scope ends with the derived DIRTY and unflushed.
            });
            drop(scope); // model removed; derived disposed by the B3 sweep
        }
        // V2 deferred reclaim: the model cell's last handle dropped above but
        // its dispose (and dirty-scrub) waits for the graveyard drain.
        SignalRuntime::drain_graveyard();

        // OBSERVABLE 1 (debug + release): quiescent teardown. The B3 sweep
        // disposed the orphaned derived and scrubbed its dirty signal.
        let pending_after_drop = SignalRuntime::has_pending();

        // OBSERVABLE 2 (debug + release): no corruption. With the derived
        // disposed and `dirty_signals` scrubbed, the next flush is a clean
        // no-op — nothing re-runs against a removed cell.
        let flush_panicked =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush)).is_err();

        (pending_after_drop, flush_panicked)
    });

    assert!(
        !pending_after_drop,
        "SD-2 fixed: after dropping a scope that owned a DIRTY derived, \
         has_pending() must be FALSE — the B3 `SignalScope::drop` Derived-\
         sweep disposed the orphaned computation and scrubbed its dirty \
         signal. A true here means the sweep regressed."
    );

    // Post-fix the recovery flush is clean in BOTH debug and release (no
    // orphaned derived to re-run, no removed-cell read). Asserted
    // unconditionally — no `#[cfg(debug_assertions)]` gate.
    assert!(
        !flush_panicked,
        "SD-2 fixed: the flush after dropping a scope with a dirty derived \
         must NOT panic — the orphaned derived was disposed by the B3 sweep \
         and `dirty_signals` was scrubbed, so the flush is quiescent. A \
         panic here means the sweep regressed."
    );
}
