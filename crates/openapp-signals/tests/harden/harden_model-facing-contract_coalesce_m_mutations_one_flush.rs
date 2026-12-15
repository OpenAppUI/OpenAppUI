//! W1 — Model-facing integration contract: coalescing of M mutations under ONE flush.
//!
//! A model-owned coalescer is an internal `epoch: Signal<u64>` plus a
//! downstream `effect` subscribed to `epoch.get()`. A model emits M cell
//! mutations per frame, each bumping the epoch (via `set` or `update`),
//! BEFORE the host pumps a single `SignalRuntime::flush()`. The contract
//! a model author relies on: the downstream effect fires **exactly once**
//! for the whole batch, and observes the LAST coalesced epoch value
//! (last-write-wins coalescing, not first-write).
//!
//! Substrate basis (verified against source):
//!   - `Graph::enqueue_write` (graph.rs:213-217) is idempotent on the
//!     signal `dirty` flag: the `if !self.signals[sig].dirty` guard pushes
//!     the signal onto `dirty_signals` AT MOST ONCE per frame.
//!   - `flush_graph` (graph.rs:300+) drains the dirty queue and runs each
//!     dirty computation at most once per round.
//!   - `SignalRuntime::flush` (runtime.rs:149) drives one drain.
//!
//! So M epoch bumps before ONE flush => the subscribing effect runs once.
//! Every EXISTING test interleaves `flush()` after each write (see
//! diamond.rs:42-43, effect_dependency_change.rs); none witnesses the
//! frame-level batch a model actually emits. This file closes that gap.
//!
//! Band-aid immunity (AP#15): the observable is an ordered
//! `Rc<RefCell<Vec<u64>>>` the effect PUSHES the observed epoch into. We
//! assert on `log.len()` (real notification count) AND `log[0]` (the real
//! coalesced value), never a bool/return-value/has_pending proxy.
//!
//! Harness: the process-global thread-affinity `OnceLock<ThreadId>`
//! (runtime.rs:44) is captured by the first thread to touch the runtime;
//! cargo spawns one OS thread per `#[test]`, so every body routes through
//! the singleton `on_main` worker (mirrors runtime.rs:869-916 /
//! auto_scope.rs:42-76). Run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
use proptest::prelude::*;

use openapp_test_worker::on_main;

/// One coalescer trial. `bump_kinds[i] == true` means bump via `update`,
/// `false` means bump via `set(prev+1)`. The returned `Vec<u64>` is the
/// ordered log of epoch values the downstream effect observed across the
/// single post-batch flush.
fn coalesce_trial(bump_kinds: &[bool]) -> Vec<u64> {
    let scope = SignalScope::new();
    scope.run(|| {
        let epoch = Signal::new(0_u64);

        let log: Rc<RefCell<Vec<u64>>> = Rc::new(RefCell::new(Vec::new()));
        let log_eff = Rc::clone(&log);
        let _eff = guarded_effect({
            let epoch = epoch.clone();
            move || {
                // Real dependency edge: the effect subscribes to `epoch`.
                let observed = epoch.get();
                log_eff.borrow_mut().push(observed);
            }
        });

        // The effect's registration run already pushed the initial epoch
        // (0). Clear so the log counts ONLY flush-driven re-runs caused
        // by the batched writes below.
        log.borrow_mut().clear();

        // The model emits M mutations in ONE frame, each bumping the
        // epoch. NO flush in between — this is the batch a real model
        // produces per frame.
        for &use_update in bump_kinds {
            if use_update {
                epoch.update(|e| *e += 1);
            } else {
                let prev = epoch.peek();
                epoch.set(prev + 1);
            }
        }

        // Host pumps exactly ONE flush for the whole frame.
        SignalRuntime::flush();

        log.borrow().clone()
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 48,
        ..ProptestConfig::default()
    })]

    /// M ∈ 1..50, mixed `set`/`update` bumps: the downstream effect fires
    /// EXACTLY ONCE for the batched frame, observing the LAST coalesced
    /// epoch value (== M, since every bump is +1 from 0).
    #[test]
    fn coalesce_m_mutations_one_flush(
        bump_kinds in proptest::collection::vec(any::<bool>(), 1..50),
    ) {
        let m = bump_kinds.len() as u64;
        let log = on_main(move || coalesce_trial(&bump_kinds));

        // Exactly-once: M intra-frame bumps + one flush => ONE re-run.
        prop_assert_eq!(
            log.len(),
            1,
            "downstream effect fired {} times for {} batched bumps + one \
             flush; expected exactly 1 (coalescing per graph.rs:214-217 + \
             runtime.rs:149). Observed log: {:?}",
            log.len(),
            m,
            log
        );

        // Last-write-wins: the single observed value is the FINAL epoch
        // (== M), proving coalescing collapses to the last write, not the
        // first.
        prop_assert_eq!(
            log[0],
            m,
            "coalesced effect observed epoch {} but the final epoch after \
             {} +1 bumps is {}; a first-write-wins or mid-batch read would \
             differ",
            log[0],
            m,
            m
        );
    }
}

/// Fixed-M smoke: 7 `set` bumps + one flush => one notification carrying 7.
/// A non-proptest pin so a CI grep for the file name finds a stable case.
#[test]
fn coalesce_seven_sets_one_flush_fires_once() {
    let log = on_main(|| coalesce_trial(&[false; 7]));
    assert_eq!(log.len(), 1, "seven batched sets must coalesce to one fire");
    assert_eq!(log[0], 7, "the single observed epoch must be the last (7)");
}
