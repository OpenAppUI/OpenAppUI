//! HARDEN — Reentrancy & panic-safety — W2.  **GREEN WITNESS (bug fixed).**
//!
//! Property (G3): a panic INSIDE an effect closure during `flush()` must be
//! ISOLATED — the runtime must stay coherent and a subsequent `Signal::get`
//! / `flush()` must not be corrupted by the panicked computation.
//!
//! **This witness is GREEN: it pins the fixed `run_computation` contract.**
//! It originally pinned a real defect; the `PopOnDrop` RAII guard in
//! `run_computation` (graph.rs) now makes the tracking-stack pop fire on the
//! panic-unwind path, so the orphan can no longer occur and this witness now
//! passes. It stays in the suite as a regression guard.
//!
//! # The bug this guards against (now fixed in graph.rs `run_computation`)
//!
//! Pre-fix, `run_computation` pushed `comp` onto `Graph::tracking_stack`,
//! then invoked the user closure `f()` with NO panic guard, and only AFTER
//! `f()` returned did it pop the stack. When `f()` panicked, the unwind
//! SKIPPED the pop, so the panicked computation's `ComputationKey` was left
//! ORPHANED on `tracking_stack`.
//!
//! The orphan was not benign. Any later `Signal::get` — even a bare one
//! outside every computation — calls `Graph::record_read` (graph.rs:201-209),
//! which reads `tracking_stack.last()` and SUBSCRIBES the read signal to
//! that orphaned (dead, still-panicking) computation. When the
//! mis-subscribed signal was later written and the graph was flushed, the
//! orphaned effect re-ran — and re-panicked. The `PopOnDrop` guard closes
//! this hole.
//!
//! # Band-aid-immunity (AP#15)
//!
//! The observable is the runtime's ACTUAL behavior on a recovery flush:
//! a `catch_unwind` around the recovery `flush()` whose `Err`/`Ok` reflects
//! whether the dead effect was wrongly re-run, plus an ordered
//! `Rc<RefCell<Vec<i32>>>` spy that proves whether the live effect ran. No
//! bool the code flips, no return value, no `has_pending` proxy.
//!
//! # Reproduction (minimal)
//!
//! ```ignore
//! let trigger = Signal::new(0);
//! let _e = effect(move || { if trigger.get() == 1 { panic!() } });
//! trigger.set(1);
//! let _ = catch_unwind(|| SignalRuntime::flush()); // effect panics
//! let other = Signal::new(0);
//! let _ = other.get();        // bare read -> subscribes `other` to the
//!                             //   ORPHANED dead effect on tracking_stack
//! other.set(5);
//! SignalRuntime::flush();     // re-runs the dead effect -> PANICS AGAIN
//! ```
//!
//! # Fixed by (applied)
//!
//! The `tracking_stack.pop()` in `run_computation` now fires on EVERY exit
//! path, including unwind, via the `PopOnDrop` RAII guard — exactly the
//! pattern the crate already uses for `WidgetTrackingGuard::drop`
//! (runtime.rs:770-784) and the scope `Pop` guard (scope.rs:59-68). The
//! landed guard:
//!
//! ```ignore
//! struct PopOnDrop<'a> { graph: &'a SharedGraph, comp: ComputationKey }
//! impl Drop for PopOnDrop<'_> {
//!     fn drop(&mut self) {
//!         let popped = self.graph.borrow_mut().tracking_stack.pop();
//!         debug_assert_eq!(popped, Some(self.comp));
//!     }
//! }
//! // ...push comp, then:
//! let _pop = PopOnDrop { graph, comp };
//! f(); // if this panics, _pop's Drop still pops the stack
//! ```
//!
//! Note this only fixes the tracking-stack leak; full effect-panic
//! isolation (a panicking effect should not abort the whole flush of OTHER
//! live effects) would additionally require `catch_unwind` around the per-
//! computation `f()` invocation in `flush_graph`. The minimal,
//! highest-value fix is the RAII pop guard.
//!
//! # Harness
//!
//! Singleton-worker `on_main` harness (runtime.rs:869-916); run with
//! `--test-threads=1`. Separate test binary so the orphaned-stack
//! corruption cannot bleed into a sibling.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// After a panic inside an effect during flush, the runtime must NOT be
/// corrupted: a fresh signal read with a bare `get()` must not be wrongly
/// subscribed to the orphaned dead effect, and a later flush must not
/// re-run it.
///
/// **GREEN** (post-fix): the `PopOnDrop` guard keeps `tracking_stack` clean
/// across the panic-unwind, so the bare `get()` no longer mis-subscribes and
/// the recovery flush does NOT re-run the dead effect.
#[test]
fn panic_in_effect_does_not_orphan_tracking_stack() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let trigger = Signal::new(0_i32);

            // Spy proving whether the panicking effect runs again later.
            let ran_again: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

            // effect-α: reads trigger, panics when trigger == 1. The spy
            // push happens on EVERY run; if it re-runs after the panic the
            // spy records a second "alpha".
            let trigger_a = trigger.clone();
            let ran_for_alpha = Rc::clone(&ran_again);
            let _ea = guarded_effect(move || {
                ran_for_alpha.borrow_mut().push("alpha");
                let v = trigger_a.get();
                if v == 1 {
                    panic!("intentional panic inside effect-α during flush (W2)");
                }
            });

            // Install run (trigger==0): one "alpha", no panic.
            assert_eq!(
                *ran_again.borrow(),
                vec!["alpha"],
                "baseline: effect-α ran once at install"
            );

            // Set trigger=1 and flush — effect-α panics inside the flush.
            // The panic skips the tracking_stack.pop(), orphaning α's comp.
            trigger.set(1);
            let flush1 = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(
                flush1.is_err(),
                "the panic inside effect-α must propagate out of flush()"
            );

            // A BRAND-NEW signal, read once with a bare get() OUTSIDE every
            // computation. `record_read` must be a no-op here — there is no
            // live computation. But the orphaned α is still on
            // tracking_stack, so `other` gets mis-subscribed to it.
            let other = Signal::new(0_i32);
            let _ = other.get();

            // Write `other` and flush. `other` legitimately has ZERO
            // subscribers, so this flush must be a clean no-op. The bug:
            // `other` was mis-subscribed to the orphaned dead α, so this
            // flush re-runs α — which re-panics on trigger==1.
            other.set(5);
            let flush2 = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));

            // LOAD-BEARING (regression guard): the recovery flush must be
            // clean. If the `PopOnDrop` guard ever regressed, the orphaned α
            // on `tracking_stack` would mis-subscribe `other` via
            // `record_read` (graph.rs:201-209) and this flush would re-run
            // the dead effect, re-panicking.
            assert!(
                flush2.is_ok(),
                "REGRESSION GUARD: flush after writing an unrelated fresh \
                 signal must NOT re-run the panicked effect. A failure here \
                 means the `run_computation` `PopOnDrop` guard regressed and \
                 the panic-unwind orphaned α on `tracking_stack`, so a later \
                 bare get() mis-subscribed via record_read (graph.rs:201-209)."
            );

            // Corroboration: α must have run EXACTLY twice — once at install
            // (trigger==0, no panic) and once in flush1 (trigger==1, which
            // panicked). The spy push (line above) precedes the panic check,
            // so the panicking flush1 run records its "alpha". The point of
            // the witness is that α is NOT run a THIRD time by flush2: a
            // re-run via the orphaned tracking_stack entry would push a third
            // "alpha" (count == 3) and re-panic. count == 2 == quiescent.
            assert_eq!(
                ran_again.borrow().iter().filter(|s| **s == "alpha").count(),
                2,
                "REGRESSION GUARD: effect-α must run exactly twice (install + \
                 the one panicking flush1 run); a count of 3 means it was \
                 wrongly re-run by flush2 via an orphaned tracking_stack \
                 entry. Spy: {:?}",
                ran_again.borrow()
            );
        });
    });
}
