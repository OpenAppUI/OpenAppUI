//! HARDENING WITNESS W5 — a default-scope `Signal::new` (one created
//! OUTSIDE any explicit `SignalScope::run`) is NOT reclaimed across
//! subsequent allocations + flushes; it is owned by the never-disposed
//! thread-local default scope (hazard H5).
//!
//! `current_or_default_scope_key` (scope.rs:179-191) routes a scopeless
//! `Signal::new` to the thread-local default scope, which is allocated
//! once and "never disposed: it lives until the thread exits"
//! (scope.rs:169). `runtime.rs:122-133` lazily allocates it once. There is
//! NO garbage collector — a retained default-scope signal LEAKS for the
//! life of the thread; it must survive arbitrary churn.
//!
//! BAND-AID-IMMUNITY (AP#15): the observable is the REAL VALUE the
//! retained signal still holds (`retained.peek()`), read AFTER allocating
//! 50 fresh signals and flushing. A signal whose owning scope had been
//! reclaimed would PANIC on `peek` (see W3) — the fact that the value
//! survives intact IS the non-reclamation proof. Not a count proxy, not a
//! has_pending proxy. We also assert `current_scope().is_none()` to pin
//! the "default scope is opaque to current_scope" contract (scope.rs:143).
//!
//! Single-worker harness mirrors `tests/auto_scope.rs`. Run with
//! `-- --test-threads=1`.

use openapp_signals::{current_scope, Signal, SignalRuntime};

use openapp_test_worker::on_main;

#[test]
fn default_scope_signal_survives_churn() {
    on_main(|| {
        // No explicit scope: this signal is owned by the default scope.
        assert!(
            current_scope().is_none(),
            "precondition: at top level (no SignalScope::run active) \
             current_scope() is None — the default scope is opaque to it \
             (scope.rs:143-151)"
        );

        let retained = Signal::new(777_i32);
        assert_eq!(retained.peek(), 777, "baseline default-scope read");

        // Churn: allocate 50 more default-scope signals + flush between.
        // None of these is held; if the default scope were ever disposed
        // or GC'd, `retained`'s cell would be removed and the final peek
        // would panic (cf. W3).
        for i in 0..50_i32 {
            let throwaway = Signal::new(i);
            throwaway.set(i * 2);
            SignalRuntime::flush();
            // current_scope() stays None throughout — still no explicit
            // scope active.
            assert!(
                current_scope().is_none(),
                "current_scope() must remain None across default-scope \
                 allocations (iteration {i})"
            );
        }

        // The retained signal's REAL VALUE survives all the churn — proof
        // it was never reclaimed (a reclaimed cell would panic on peek).
        assert_eq!(
            retained.peek(),
            777,
            "the retained default-scope signal must still hold its value \
             after 50 allocations + flushes — the default scope is never \
             disposed (scope.rs:169), so the signal is LEAKED, not GC'd"
        );

        // And it remains fully writable.
        retained.set(888);
        assert_eq!(retained.peek(), 888, "retained signal still writable");
    });
}
