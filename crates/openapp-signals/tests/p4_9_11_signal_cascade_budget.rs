//! **P4.9.11 — perf-signal-4: the in-frame signal cascade does LINEAR work —
//! one write re-evaluates each dependent exactly once** (card `w5-59`).
//!
//! # What this pins
//!
//! A propagation regression (a quadratic re-notify, an effect re-run that
//! should dedup, a derived evaluated once per path instead of once per write)
//! costs frame time while the RSS budget and the cascade-correctness tests
//! stay GREEN. This file pins that WORK directly: a source feeding a wide
//! fan-out (500 derived), a deep chain (200 derived) and 100 effects over the
//! fan-out; each write + flush must evaluate exactly 500 + 200 derived and run
//! exactly 100 effects, on every write. The counts come from the algorithm
//! (every dependent is dirty exactly once per write), not from a run.
//!
//! Construction is pinned too (card `w5-66`): each `derived()` evaluates its
//! closure exactly twice before it returns (an untracked run for the output
//! cell's first value, then the tracked dependency run: a cell needs a `T`
//! before it exists, and the owner-first rule forbids tracked user code
//! before the owning handle exists), each `effect()` runs once, and the
//! settling flush re-runs nothing.
//!
//! It replaced a wall-clock p99 against a committed nanosecond baseline,
//! which read 0.47 ms on a quiet box and 18.77 ms under load (card `w5-59`):
//! the milliseconds were the machine, never the invariant.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]
#![allow(clippy::cast_possible_truncation)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, ReadSignal, Signal, SignalRuntime, SignalScope};

// ── Singleton main-thread worker (signals runtime thread-affinity). ─────
use openapp_test_worker::on_main;

/// Wide fan-out: one source feeds this many single-input derived signals.
const FANOUT: usize = 500;
/// Deep chain: a derived chain of this depth off the source.
const CHAIN_DEPTH: usize = 200;
/// Effects subscribed to the fan-out (so the cascade re-runs effects).
const EFFECTS: usize = 100;

// SEAM-WITNESS-REVERT-ARM: make a derived re-evaluate twice per write (or an effect re-run on a second notify) → the exact per-write counts break → RED, while the RSS budget and cascade correctness stay GREEN.
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=work-count; mechanism=a source Signal feeding 500 derived (fan-out) + a 200-deep derived chain + 100 effects over the fan-out; counters inside the closures read exactly 2 × 700 derived evaluations + 100 effect runs at construction and 0 more on the settling flush (w5-66: untracked value run + tracked dependency run, owner-first), then exactly 700 derived evaluations and 100 effect runs per write + SignalRuntime::flush(), on each of three writes (perf-signal-4, w5-59)
#[test]
fn signal_cascade_evaluates_each_dependent_once_per_write() {
    on_main(|| {
        let _scope = SignalScope::new();
        let source: Signal<u32> = Signal::new(0);
        let derived_runs = Rc::new(Cell::new(0u64));
        let effect_runs = Rc::new(Cell::new(0u64));

        // Wide fan-out: FANOUT single-input derived off the source.
        let fan: Vec<ReadSignal<u32>> = (0..FANOUT)
            .map(|_| {
                let (s, n) = (source.clone(), Rc::clone(&derived_runs));
                derived(move || {
                    n.set(n.get() + 1);
                    s.get().wrapping_add(1)
                })
            })
            .collect();

        // Deep chain: each derived reads the previous (depth CHAIN_DEPTH).
        let mut prev = source.read_only();
        let mut chain: Vec<ReadSignal<u32>> = Vec::with_capacity(CHAIN_DEPTH);
        for _ in 0..CHAIN_DEPTH {
            let (p, n) = (prev, Rc::clone(&derived_runs));
            let d = derived(move || {
                n.set(n.get() + 1);
                p.get().wrapping_add(1)
            });
            chain.push(d.clone());
            prev = d;
        }

        // Effects subscribed to the fan-out (the cascade re-runs these).
        let _effects: Vec<_> = (0..EFFECTS)
            .map(|i| {
                let (s, n) = (fan[i % fan.len()].clone(), Rc::clone(&effect_runs));
                guarded_effect(move || {
                    n.set(n.get() + 1);
                    std::hint::black_box(s.get());
                })
            })
            .collect();

        // Construction (card w5-66): each `derived()` evaluates its closure
        // exactly TWICE before it returns, and each `effect()` runs once.
        // Designed: `derived_core` first runs the closure UNTRACKED to get a
        // real `T` for the output cell (a cell cannot exist without one), then
        // runs it TRACKED to record the dependency set — and the owner-first
        // rule (F-A, `adv_break_v2::g1/r1`) forbids running tracked user code
        // before the owning handle (and so the cell) exists. The tracked run's
        // write is a memo no-op, so the settling flush re-runs nothing.
        assert_eq!(
            (derived_runs.get(), effect_runs.get()),
            (2 * (FANOUT + CHAIN_DEPTH) as u64, EFFECTS as u64),
            "[perf-signal-4] construction: each of the {FANOUT} + {CHAIN_DEPTH} derived must \
             evaluate exactly twice (one untracked value run, one tracked dependency run) and \
             each of the {EFFECTS} effects run once at registration (derived, effects)"
        );
        // Settle construction: nothing is dirty.
        SignalRuntime::flush();
        assert_eq!(
            (derived_runs.get(), effect_runs.get()),
            (2 * (FANOUT + CHAIN_DEPTH) as u64, EFFECTS as u64),
            "[perf-signal-4] the settling flush after construction must re-run nothing \
             (the registration runs' writes are memo no-ops) (derived, effects)"
        );

        for write in 1..=3u32 {
            derived_runs.set(0);
            effect_runs.set(0);
            source.set(write);
            SignalRuntime::flush();
            assert_eq!(
                (derived_runs.get(), effect_runs.get()),
                ((FANOUT + CHAIN_DEPTH) as u64, EFFECTS as u64),
                "[perf-signal-4] write {write}: one write must evaluate each of the {FANOUT} + \
                 {CHAIN_DEPTH} derived exactly once and run each of the {EFFECTS} effects exactly \
                 once (derived, effects)"
            );
            // Sanity: the cascade propagated (the deep chain's tail tracks the
            // source + depth).
            assert_eq!(
                chain.last().expect("non-empty chain").get(),
                write + CHAIN_DEPTH as u32
            );
        }
    });
}
