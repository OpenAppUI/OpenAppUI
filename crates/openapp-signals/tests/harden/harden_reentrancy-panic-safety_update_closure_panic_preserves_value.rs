//! HARDEN — Reentrancy & panic-safety — W1.
//!
//! Property (G5): a [`Signal::update`] whose user closure PANICS must NOT
//! commit a partial write. The cell preserves its pre-`update` value, and
//! the runtime survives (a subsequent `set` + `peek` round-trips).
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! The observable is the REAL signal cell value read back via
//! `signal.peek()` — not a bool the code flips, not a return value, not a
//! `has_pending` proxy. The closure assigns `*v = 999` and THEN panics; if
//! the implementation wrote the partially-mutated local back to the cell on
//! the unwind path, `peek()` would return `999` and this witness would flip
//! RED. The pin survives only because `Signal::update`
//! (`crates/openapp-signals/src/signal.rs:924-950`) runs the user closure
//! on a CLONED local OUTSIDE the graph borrow, then re-acquires
//! `borrow_mut` and writes back ONLY on normal return (line 924 `f(&mut
//! local)` precedes the write-back block at lines 936-950). A panic in `f`
//! unwinds past the write-back, so the cell keeps the pre-update value.
//! Note the scope: this closure commits no write of its own. One that
//! self-`set`s before panicking leaves THAT write standing — the unwind
//! discards `update`'s write-back and nothing else (signal.rs:798-830,
//! pinned by `adv_break_v2.rs::r7_*`).
//!
//! Reverting that ordering (e.g. an in-place `borrow_mut`-across-closure
//! shape that mutates the cell directly) flips this RED.
//!
//! # Harness
//!
//! Routes every body through a singleton worker thread (the canonical
//! `on_main` pattern from `runtime.rs:869-916` / `auto_scope.rs:42-76`)
//! because the process-global thread-affinity `OnceLock<ThreadId>`
//! (`runtime.rs:44`) tolerates exactly one thread per test binary. Run with
//! `--test-threads=1`.

use openapp_signals::{Signal, SignalScope};

use openapp_test_worker::on_main;

/// A panicking `update` closure leaves the cell at its pre-update value;
/// the runtime is still usable afterwards.
///
/// Observable chain (all REAL cell state):
///   1. `s.peek() == 7` before (baseline).
///   2. `s.update(|v| { *v = 999; panic!() })` is caught → `result.is_err()`.
///   3. `s.peek() == 7` STILL (no partial write committed) — load-bearing.
///   4. `s.set(5); s.peek() == 5` (runtime survived the unwind).
#[test]
fn update_closure_panic_preserves_value_and_runtime_survives() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(7_i32);
            assert_eq!(s.peek(), 7, "baseline: cell holds the initial value");

            // The closure mutates the local to 999 then panics. If the
            // write-back fired on the unwind path, peek() would return 999.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                s.update(|v| {
                    *v = 999;
                    panic!("intentional panic inside update closure (W1)");
                });
            }));
            assert!(
                result.is_err(),
                "the panic inside the update closure must propagate out of update"
            );

            // LOAD-BEARING: the cell must still hold 7 — the partially
            // mutated local (999) was never written back.
            assert_eq!(
                s.peek(),
                7,
                "panic in update closure must NOT commit a partial write \
                 (signal.rs:924-950 — write-back is after f(&mut local))"
            );

            // Liveness probe: the runtime is still coherent after the
            // caught panic — a fresh set + peek round-trips.
            s.set(5);
            assert_eq!(
                s.peek(),
                5,
                "runtime survived the caught panic; set/peek still work"
            );
        });
    });
}
