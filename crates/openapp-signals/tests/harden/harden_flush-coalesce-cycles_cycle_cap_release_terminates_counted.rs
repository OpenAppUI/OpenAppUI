//! HARDEN — Flush, coalescing & dependency cycles — Witness W5 (RELEASE).
//!
//! **GAP-C (H6) release arm.** `cycle_detection.rs::release_breaks_at_
//! iteration_cap` proves only that the cyclic `flush()` RETURNS (doesn't
//! hang) — a termination-only witness that cannot distinguish a cap of 8
//! from a cap of 800. This witness upgrades it to a COUNTED observable:
//! the cycle body ran a bounded (~cap) number of times, NOT infinite, and
//! the runtime stays usable afterward.
//!
//! **Property pinned (release builds).** The same 2-node feedback loop
//! does NOT panic; `flush()` returns; the effect body ran
//! `1 < runs <= FLUSH_ITER_CAP + margin` times (the release cap halt at
//! `graph.rs:435-437` + the `log::error!` path at `runtime.rs:167-177`);
//! and a subsequent UNRELATED signal write + flush fires its own effect
//! exactly once (runtime not corrupted by the cycle break).
//!
//! **Band-aid-immunity (AP#15).** Two real observables: a
//! `Rc<RefCell<Vec<()>>>` counting cycle-body runs, and a
//! `Rc<RefCell<Vec<i32>>>` the post-cycle unrelated effect pushes into.
//! Neither is a return value / bool / `has_pending` proxy.
//!
//! **Profile.** Reachable ONLY via
//! `cargo test -p openapp-signals --release` (the body is gated
//! `#[cfg(not(debug_assertions))]`). Under default `cargo test` (dev
//! profile, debug-assertions ON) the cfg arm compiles to nothing and the
//! file reports "0 tests". CI MUST run BOTH profiles to cover W4 (debug)
//! + W5 (release).
//!
//! **Harness.** Singleton-worker mirror (`runtime.rs:869-916`); run with
//! `-- --test-threads=1`.

#![forbid(unsafe_code)]

#[cfg(not(debug_assertions))]
use std::cell::RefCell;
#[cfg(not(debug_assertions))]
use std::rc::Rc;

#[cfg(not(debug_assertions))]
use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

#[allow(dead_code)]
fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_test_worker::on_main(f)
}

/// Mirror of the `pub(crate)` `FLUSH_ITER_CAP`. See W4 for why mirroring
/// (not importing) is the cap-bump tripwire.
#[cfg(not(debug_assertions))]
const CAP_MIRROR: usize = 8;

/// W5 (release) — the cycle terminates with a bounded body-count and
/// leaves the runtime usable.
#[cfg(not(debug_assertions))]
#[test]
fn cycle_cap_release_terminates_with_bounded_reruns_and_usable_runtime() {
    let (cycle_runs, post_cycle_observed) = on_main(|| {
        let scope = SignalScope::new();

        let runs: Rc<RefCell<Vec<()>>> = Rc::new(RefCell::new(Vec::new()));
        let post: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let runs_out = Rc::clone(&runs);
        let post_out = Rc::clone(&post);

        scope.run(|| {
            // ── Phase 1: the cycle.
            // V2: `Signal<T>` is an OWNING `Rc` handle, not `Copy` — each
            // closure that captures `a` clones it, exactly as the W4 debug
            // twin does. (This release arm was never migrated off the pre-V2
            // `Copy` idiom, which is why the release test profile stopped
            // compiling; see `xtask_release_test_profile_builds`.)
            let a = Signal::new(0_i32);
            let b = derived({
                let a = a.clone();
                move || a.get() + 1
            });

            let spy = Rc::clone(&runs);
            let _eff = guarded_effect({
                let a = a.clone();
                move || {
                    spy.borrow_mut().push(());
                    let new_b = b.get();
                    a.set(new_b);
                }
            });
            runs.borrow_mut().clear();

            a.set(1);
            // Release flush logs + returns (no panic). If the runtime
            // looped forever this would hang the test.
            SignalRuntime::flush();

            // ── Phase 2: the runtime is still usable. A fresh, unrelated
            // signal + effect must behave normally — fire exactly once on
            // a write + flush.
            let c = Signal::new(0_i32);
            let post_spy = Rc::clone(&post);
            let _eff2 = guarded_effect({
                let c = c.clone();
                move || {
                    let v = c.get();
                    post_spy.borrow_mut().push(v);
                }
            });
            post.borrow_mut().clear(); // drop the registration run

            c.set(42);
            SignalRuntime::flush();
        });

        let runs_len = runs_out.borrow().len();
        let post_vec = post_out.borrow().clone();
        (runs_len, post_vec)
    });

    // LOAD-BEARING: the cycle body ran more than once but was capped.
    assert!(
        cycle_runs > 1,
        "W5 (release, LOAD-BEARING): the cycle body MUST run more than \
         once. Observed {cycle_runs} runs."
    );
    assert!(
        cycle_runs <= 2 * CAP_MIRROR,
        "W5 (release, LOAD-BEARING): the cycle body MUST run a BOUNDED \
         (~FLUSH_ITER_CAP = {CAP_MIRROR}) number of times — the release \
         cap halt at graph.rs:435-437. Observed {cycle_runs} runs. A \
         cap-bump regression would blow past this."
    );

    // LOAD-BEARING: the runtime survived the cycle break — an unrelated
    // effect fired exactly once observing the written value.
    assert_eq!(
        post_cycle_observed,
        vec![42],
        "W5 (release, LOAD-BEARING): after the cycle broke, the runtime \
         MUST stay usable — a fresh unrelated signal write + flush fires \
         its effect exactly once observing the written value. Observed: \
         {post_cycle_observed:?}."
    );
}
