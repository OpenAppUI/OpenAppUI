//! HARDEN — Reentrancy & panic-safety — W3.  **GREEN WITNESS (bug fixed).**
//!
//! Property (G4): a panic INSIDE a `derived` closure during `flush()`
//!   (a) leaves the derived's output cell at its PRIOR value (GREEN half —
//!       `write_derived_memoized`, signal.rs:455-483, is never reached), AND
//!   (b) leaves the runtime UNCORRUPTED for a later read/flush (now GREEN —
//!       the shared `run_computation` `PopOnDrop` guard keeps the tracking
//!       stack clean across the unwind, same fix as W2).
//!
//! **This witness is GREEN**: half (a) always passed; half (b) now passes
//! because the `derived` recompute runs through the SAME `run_computation`
//! path as an effect, and that path now installs the `PopOnDrop` RAII guard.
//! A panic in the closure still unwinds past `write_derived_memoized`
//! (derived.rs:79) — so the value is unchanged — but the guard now pops the
//! tracking stack on the unwind, so no computation is orphaned, no later
//! bare `Signal::get` mis-subscribes, and the next flush is clean. It stays
//! in the suite as a regression guard.
//!
//! # Band-aid-immunity (AP#15)
//!
//! Observables: (1) the derived output cell read via `d.peek()` (real
//! signal state); (2) a `catch_unwind` around the recovery flush whose
//! Ok/Err reflects whether the orphaned derived was wrongly re-run.
//!
//! # Fixed by (applied)
//!
//! Same fix as W2: an RAII pop guard (`PopOnDrop`) around `f()` in
//! `run_computation` (graph.rs) so the `tracking_stack.pop()` fires on
//! unwind, mirroring `WidgetTrackingGuard::drop` (runtime.rs:770-784) and
//! the scope `Pop` guard (scope.rs:59-68). The derived value-unchanged half
//! was always correct (the write genuinely never happens on the unwind);
//! only the orphaned tracking-stack entry needed the guard, which is now in
//! place.
//!
//! # Harness
//!
//! Singleton-worker `on_main` harness; `--test-threads=1`; own binary.

use openapp_signals::{derived, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// A panic inside a derived recompute during flush leaves the output cell
/// unchanged AND leaves the runtime uncorrupted — the `PopOnDrop` guard in
/// `run_computation` keeps the tracking stack clean across the unwind, so no
/// orphaned tracking-stack entry remains (regression guard, GREEN post-fix).
#[test]
fn panic_in_derived_value_unchanged_and_no_tracking_orphan() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let dep = Signal::new(0_i32);

            // derived: doubles dep, but panics when dep == 1.
            let dep_d = dep.clone();
            let d = derived(move || {
                let v = dep_d.get();
                if v == 1 {
                    panic!("intentional panic inside derived closure during flush (W3)");
                }
                v * 2
            });

            // Seed: at dep==0 the derived computed 0 at registration.
            SignalRuntime::flush();
            assert_eq!(d.peek(), 0, "baseline: derived(dep*2) with dep==0 is 0");

            // Set dep=1 → derived recompute panics inside flush. The panic
            // unwinds past write_derived_memoized AND the tracking_stack pop.
            dep.set(1);
            let flush1 = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(
                flush1.is_err(),
                "the panic inside the derived closure must propagate out of flush()"
            );

            // GREEN half — LOAD-BEARING: the derived output cell still holds
            // 0; `write_derived_memoized` (derived.rs:79) was never reached.
            assert_eq!(
                d.peek(),
                0,
                "derived output cell must keep its prior value (0) after the \
                 closure panicked"
            );

            // RED half — a BRAND-NEW unrelated signal, read once with a bare
            // get() outside every computation. `record_read` should be a
            // no-op, but the orphaned derived comp is still on
            // tracking_stack, so `other` is mis-subscribed to it.
            let other = Signal::new(0_i32);
            let _ = other.get();

            // Writing `other` (which legitimately has zero subscribers) and
            // flushing must be a clean no-op. The bug: `other` was
            // mis-subscribed to the orphaned panicking derived, so this
            // flush re-runs it and re-panics on dep==1.
            other.set(5);
            let flush2 = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(
                flush2.is_ok(),
                "BUG: flush after writing an unrelated fresh signal re-ran the \
                 ORPHANED panicked derived (graph.rs:567 pop skipped on \
                 unwind; later bare get() mis-subscribed via record_read \
                 graph.rs:201-209). The runtime is corrupted after the \
                 isolated derived panic."
            );
        });
    });
}
