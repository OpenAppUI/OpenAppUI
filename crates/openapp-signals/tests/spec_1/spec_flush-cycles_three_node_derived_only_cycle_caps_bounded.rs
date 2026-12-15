//! SPEC — Flush, coalescing & cycles (exhaustive) — W-A1.
//!
//! **Gap closed.** The harden_/seam_ floor's cycle witnesses are all
//! 2-node (`a` + a single `derived` `b` + one effect). The cap is enforced
//! per-computation (graph.rs:395-397 derived arm, graph.rs:440-442 effect
//! arm) and is node-count-agnostic, but the multi-node topology is never
//! exercised. This witness drives a 3-NODE feedback loop:
//!
//! ```text
//!   a : Signal<i32>
//!   b = derived(|| a.get() + 1)     // node 1
//!   c = derived(|| b.get() + 1)     // node 2
//!   effect: reads c, writes a = c   // node 3 — re-arms the loop
//! ```
//!
//! Each value strictly grows (`a → a+2` every round), so the `==` memo
//! gate (signal.rs:484) can NEVER break the loop — it is a genuine
//! non-converging cycle. The flush MUST terminate at the iteration cap
//! rather than spin forever.
//!
//! **Band-aid-immunity (AP#15).** The observable is an ordered
//! `Rc<RefCell<Vec<i32>>>` the EFFECT pushes its observed `c` value into
//! on each run, cloned OUT of the flush closure so it survives the
//! debug-panic unwind. We assert the body ran a BOUNDED number of times
//! that is genuinely > 2 (a real multi-round loop, not a single run) and
//! <= 2*CAP (the cap halted it). The caught-panic substring (debug) is
//! corroborating, not load-bearing.
//!
//! **Profile split.** Debug: the cyclic flush panics with "cycle
//! detected"; we catch it and assert boundedness. Release: the flush
//! returns (logs + breaks) and we assert the same boundedness. The two
//! arms are cfg-mutually-exclusive, mirroring W4/W5.
//!
//! **Classification.** GREEN-coverage — pure tests-only addition exercising
//! an untested topology; no src change needed.
//!
//! **Harness.** Singleton-worker `on_main` (runtime.rs:899); run with
//! `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// `FLUSH_ITER_CAP` is `pub(crate)`; the test mirrors its value. A
/// regression bumping the real cap blows past `2 * CAP_MIRROR` and turns
/// this RED — the cap-bump regression we want to catch.
const CAP_MIRROR: usize = 8;

/// W-A1 (DEBUG) — a 3-node derived-only feedback loop panics on cap
/// overflow AND the effect body ran a bounded (> 2, <= 2*CAP) number of
/// times.
#[cfg(debug_assertions)]
#[test]
fn three_node_cycle_debug_panics_bounded() {
    let (runs, panicked, msg) = on_main(|| {
        let scope = SignalScope::new();
        let runs: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let runs_out = Rc::clone(&runs);

        let (panicked, msg) = scope.run(|| {
            let a = Signal::new(0_i32);
            let b = derived({
                let a = a.clone();
                move || a.get() + 1
            });
            let c = derived(move || b.get() + 1);

            let spy = Rc::clone(&runs);
            let _eff = guarded_effect({
                let a = a.clone();
                move || {
                    let v = c.get();
                    spy.borrow_mut().push(v);
                    // Re-arm: write a = c. Each round grows a strictly, so the
                    // memo gate can never compare-equal and stop the loop.
                    a.set(v);
                }
            });

            // Drop the registration-run marker(s).
            runs.borrow_mut().clear();

            a.set(100); // kick the loop
            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            let msg = caught.as_ref().err().map(|e| {
                e.downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default()
            });
            (caught.is_err(), msg)
        });

        let len = runs_out.borrow().len();
        (len, panicked, msg)
    });

    assert!(
        panicked,
        "W-A1 (debug): the 3-node cyclic flush MUST panic on cap overflow."
    );
    assert!(
        msg.as_deref().unwrap_or("").contains("cycle detected"),
        "W-A1 (debug): the cycle panic SHOULD carry \"cycle detected\"; \
         got {:?}.",
        msg
    );

    // LOAD-BEARING: genuinely multi-round (not a 2-node single hop) and
    // bounded by the cap.
    assert!(
        runs > 2,
        "W-A1 (debug, LOAD-BEARING): the 3-node loop body MUST run more \
         than twice — a real multi-round feedback loop. Observed {runs}."
    );
    assert!(
        runs <= 2 * CAP_MIRROR,
        "W-A1 (debug, LOAD-BEARING): the loop body MUST run a BOUNDED \
         number of times (~FLUSH_ITER_CAP = {CAP_MIRROR}). Observed \
         {runs}. A cap-bump (or removed per-flush iter_count reset, \
         graph.rs:339-341) would blow past this."
    );
}

/// W-A1 (RELEASE) — the same 3-node loop TERMINATES (no panic) and the
/// effect body ran a bounded (> 2, <= 2*CAP) number of times.
#[cfg(not(debug_assertions))]
#[test]
fn three_node_cycle_release_terminates_bounded() {
    let runs = on_main(|| {
        let scope = SignalScope::new();
        let runs: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let runs_out = Rc::clone(&runs);

        scope.run(|| {
            // V2: `Signal<T>` is an OWNING `Rc` handle, not `Copy` — each
            // closure that needs `a` gets its own clone, exactly as the debug
            // twin above does. (Before the V2 token redesign both arms could
            // rely on `Copy`; only the debug arm was migrated, which is how
            // this target stopped compiling under `--release`.)
            let a = Signal::new(0_i32);
            let b = derived({
                let a = a.clone();
                move || a.get() + 1
            });
            let c = derived(move || b.get() + 1);

            let spy = Rc::clone(&runs);
            let _eff = guarded_effect({
                let a = a.clone();
                move || {
                    let v = c.get();
                    spy.borrow_mut().push(v);
                    a.set(v);
                }
            });

            runs.borrow_mut().clear();

            a.set(100);
            // Release: no panic — the runtime logs + breaks at the cap.
            SignalRuntime::flush();
        });

        runs_out.borrow().len()
    });

    assert!(
        runs > 2,
        "W-A1 (release, LOAD-BEARING): the 3-node loop body MUST run more \
         than twice. Observed {runs}."
    );
    assert!(
        runs <= 2 * CAP_MIRROR,
        "W-A1 (release, LOAD-BEARING): the loop body MUST terminate \
         bounded (~FLUSH_ITER_CAP = {CAP_MIRROR}). Observed {runs}."
    );
}
