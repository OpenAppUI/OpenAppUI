//! **Adversarial V2 ownership suite — SOAK & STRESS lens.**
//!
//! `v2_ownership_witnesses.rs` pins the token model's contract in the small:
//! one handle, one clone, a 12-link cascade. This file attacks the SAME
//! contract in the large, where reclaim bugs actually live: sustained churn,
//! thousand-deep ownership cascades, hundreds of live computations torn down
//! out of order, scope storms, and alternating drain/flush pumping.
//!
//! Every test is an attack, not a demonstration. The properties under fire:
//!
//! * **Boundedness.** N mint/drop cycles leave `signal_count()` /
//!   `computation_count()` / `scope_count()` at the pre-churn baseline — not
//!   "roughly", exactly. A per-cycle residue of +1 is invisible at N=3 and
//!   fatal at N=10_000.
//! * **Cascade completeness in ONE drain.** `drain_graveyard` loops until
//!   quiescent; a 1000-link ownership chain must fully reclaim in a single
//!   call, iteratively (no per-link recursion → no stack blowup).
//! * **Order independence.** 500 effects, each the sole owner of a private
//!   cell, torn down in a deterministic index-scrambled order with flushes
//!   interleaved, must reclaim exactly as cleanly as in-order teardown.
//! * **Mid-flight reclaim.** Dropping the last handle DURING a flush (from an
//!   effect body) — including a re-entrant `drain_graveyard()` from inside
//!   that body — must reclaim without panicking or wedging the graph.
//! * **Wake-channel hygiene.** A written-then-orphaned signal must not leave
//!   residue in `dirty_signals` (a dirty key nobody can ever drain is a
//!   `has_pending()` busy-spin).
//! * **The lingering-handle hazard, demonstrated positively.** V2's one
//!   remaining liveness footgun is a forgotten clone in a long-lived registry.
//!   It must pin EXACTLY +1 cell — no more (over-retention) and no less
//!   (premature reclaim behind a live handle) — and release on removal.
//!
//! The `on_main` singleton-worker idiom below is mandatory: libtest runs test
//! fns on a thread pool and the signal runtime pins to whichever thread first
//! touches it. Each `#[test]` body is submitted as ONE job, so a body observes
//! its own baseline atomically.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_signals::leak_check::LeakSnapshot;
use openapp_signals::leak_sentinel::{self, MintKind};
use openapp_signals::{
    derived, effect, guarded_effect, EffectHandle, ReadSignal, Signal, SignalRuntime, SignalScope,
    SignalSetFallback,
};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (the house
// idiom; see v2_ownership_witnesses.rs / seam_d2_l1_re_entrant_borrow_diagnostic.rs).
// =========================================================================

use openapp_test_worker::on_main;

/// Drain first so residue from an earlier phase never skews a count delta.
fn settled_count() -> usize {
    SignalRuntime::drain_graveyard();
    SignalRuntime::signal_count()
}

/// Deterministic index scramble over `0..n`. `stride` is coprime with `n`, so
/// `i -> (i * stride + 1) % n` is a permutation — a reproducible "random-ish"
/// teardown order with zero RNG dependency.
fn scrambled(n: usize, stride: usize) -> Vec<usize> {
    debug_assert_eq!(gcd(n, stride), 1, "stride must be coprime with n");
    let order: Vec<usize> = (0..n).map(|i| (i * stride + 1) % n).collect();
    let mut seen = vec![false; n];
    for &i in &order {
        assert!(!seen[i], "scramble must be a permutation");
        seen[i] = true;
    }
    order
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// A generous ceiling for the soak loops. Not a perf gate — a *hang* gate:
/// an accidental O(n^2) reclaim path (e.g. a graveyard that re-scans instead
/// of `mem::take`ing) turns these loops from seconds into forever.
const SOAK_WALL_CEILING: Duration = Duration::from_secs(120);

// =========================================================================
// 1. Sustained churn — 10k mint/clone/drop cycles, writes + flushes woven in.
// =========================================================================

#[test]
fn s1_sustained_10k_mint_clone_drop_churn_returns_to_baseline() {
    on_main(|| {
        const N: usize = 10_000;
        let started = Instant::now();
        let baseline = settled_count();

        // One long-lived signal so every interleaved flush has real work: the
        // churn must not be able to hide behind a no-op flush path.
        let pump = Signal::new(0_u64);
        let after_pump = settled_count();
        assert_eq!(after_pump, baseline + 1, "the pump signal is the only add");

        let mut worst_seen = 0_usize;
        for i in 0..N {
            // Mint → fan out to three co-owners → release them in an order
            // that is NOT the mint order (the original goes first).
            let s = Signal::new(i as i64);
            let c1 = s.clone();
            let c2 = c1.clone();
            drop(s);
            assert_eq!(
                c2.peek(),
                i as i64,
                "co-owners still read after the original drops"
            );
            drop(c1);
            drop(c2);

            if i % 100 == 99 {
                pump.set(i as u64);
                SignalRuntime::flush();
                // The flush's terminal drain is the ONLY reclaim point being
                // exercised here — no explicit drain_graveyard() call.
                let live = SignalRuntime::signal_count();
                worst_seen = worst_seen.max(live);
                assert_eq!(
                    live,
                    baseline + 1,
                    "after flush #{} the churned cells are all reclaimed \
                     (pump is the sole survivor)",
                    i / 100
                );
            }
        }

        assert_eq!(
            worst_seen,
            baseline + 1,
            "the live-cell high-water mark across 100 flushes never exceeded \
             baseline+pump — the graveyard is drained, not accumulated"
        );
        assert_eq!(pump.peek(), (N - 1) as u64, "the pump kept its last write");

        drop(pump);
        assert_eq!(
            settled_count(),
            baseline,
            "10k cycles + pump reclaim to flat"
        );

        let elapsed = started.elapsed();
        assert!(
            elapsed < SOAK_WALL_CEILING,
            "10k churn cycles took {elapsed:?} (> {SOAK_WALL_CEILING:?}) — \
             reclaim is not O(1) per cell"
        );
    });
}

// =========================================================================
// 2. Thousand-deep ownership cascade, reclaimed by ONE drain call.
// =========================================================================

/// Recursive ownership payload: each link's value owns the ONLY handle to the
/// next link's cell. `!Send` by construction, so it can only be built through
/// the `new_shared_payload` escape hatch — which is the point.
enum Link {
    End,
    // Never READ — the field exists purely to OWN the next link's handle. That
    // is the whole payload-cascade mechanism under test, so the dead-code lint
    // is wrong here rather than the code.
    #[allow(dead_code)]
    Next(Signal<Link>),
}

#[test]
fn s2_thousand_link_ownership_cascade_reclaims_in_one_drain_iteratively() {
    on_main(|| {
        const N: usize = 1000;
        let started = Instant::now();
        let baseline = settled_count();

        let mut head: Signal<Link> = Signal::new_shared_payload(Link::End);
        for _ in 1..N {
            let link: Signal<Link> = Signal::new_shared_payload(Link::End);
            link.set(Link::Next(head));
            head = link;
        }
        SignalRuntime::flush();
        assert_eq!(
            settled_count(),
            baseline + N,
            "the chain holds N live cells"
        );

        // Dropping the head releases exactly ONE handle. Every other cell is
        // orphaned only transitively, one payload-drop at a time. A drain that
        // did not loop-until-quiescent would reclaim 1 cell and leave 999.
        drop(head);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "ONE drain call reclaimed the entire {N}-link cascade"
        );
        // A second drain must find nothing (no double-dispose, no residue).
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "the drain is idempotent"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "no dirty residue from the chain writes"
        );

        let elapsed = started.elapsed();
        assert!(
            elapsed < SOAK_WALL_CEILING,
            "the {N}-link cascade took {elapsed:?} (> {SOAK_WALL_CEILING:?})"
        );
    });
}

// =========================================================================
// 3. 500 effects, each the SOLE owner of a private cell, torn down scrambled.
// =========================================================================

#[test]
fn s3_five_hundred_effects_torn_down_scrambled_reclaim_their_private_cells() {
    on_main(|| {
        const N: usize = 500;
        let baseline_signals = settled_count();
        let baseline_comps = SignalRuntime::computation_count();

        let mut handles: Vec<Option<EffectHandle>> = Vec::with_capacity(N);
        for i in 0..N {
            // The closure MOVES the only handle: the effect's computation cell
            // is the cell's sole owner. Disposing the effect must therefore
            // reclaim the cell, transitively, via the closure drop.
            let private = Signal::new(i as i32);
            handles.push(Some(guarded_effect(move || {
                let _ = private.get();
            })));
        }
        SignalRuntime::flush();
        assert_eq!(
            settled_count(),
            baseline_signals + N,
            "each effect co-owns exactly one private cell"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            baseline_comps + N,
            "N effect computations are live"
        );

        // 397 is coprime with 500 — a deterministic non-sequential teardown.
        let order = scrambled(N, 397);
        for (dropped, &idx) in order.iter().enumerate() {
            handles[idx] = None;
            if dropped % 50 == 49 {
                // Flushing MID-teardown is the adversarial part: the flush walks
                // the surviving computations while freshly-orphaned cells sit in
                // the graveyard, then drains them at its end.
                SignalRuntime::flush();
                let remaining = N - (dropped + 1);
                assert_eq!(
                    SignalRuntime::signal_count(),
                    baseline_signals + remaining,
                    "after {} scrambled disposals exactly {remaining} private cells remain",
                    dropped + 1
                );
                assert_eq!(
                    SignalRuntime::computation_count(),
                    baseline_comps + remaining,
                    "computation count tracks the disposals one-for-one"
                );
            }
        }

        assert_eq!(
            settled_count(),
            baseline_signals,
            "all private cells reclaimed"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            baseline_comps,
            "all effect computations disposed"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "teardown left no pending work"
        );
    });
}

// =========================================================================
// 4. Scope storm — 100 scopes x 20 computations, with handle escape.
// =========================================================================

#[test]
fn s4_scope_storm_100x20_leaves_counts_flat_and_escaped_handles_alive() {
    on_main(|| {
        const SCOPES: usize = 100;
        const DERIVEDS: usize = 10;
        const EFFECTS: usize = 10;
        let started = Instant::now();

        let baseline_signals = settled_count();
        let baseline_comps = SignalRuntime::computation_count();
        let baseline_scopes = SignalRuntime::scope_count();

        // Handles that ESCAPE their minting scope: the whole point of V2 is
        // that a scope drop must not touch these cells.
        let mut escaped_sources: Vec<Signal<i32>> = Vec::with_capacity(SCOPES);
        let mut escaped_deriveds: Vec<ReadSignal<i32>> = Vec::with_capacity(SCOPES * DERIVEDS);

        let mut scopes: Vec<SignalScope> = Vec::with_capacity(SCOPES);
        for s in 0..SCOPES {
            let scope = SignalScope::new();
            scope.run(|| {
                let src = Signal::new(s as i32);
                for d in 0..DERIVEDS {
                    let src = src.clone();
                    escaped_deriveds.push(derived(move || src.get() * (d as i32 + 1)));
                }
                for _ in 0..EFFECTS {
                    let src = src.clone();
                    // `persist` hands sole ownership to the scope, so the scope
                    // sweep — not a handle drop — is what must dispose it.
                    effect(move || {
                        let _ = src.get();
                    });
                }
                escaped_sources.push(src);
            });
            scopes.push(scope);
        }
        SignalRuntime::flush();

        let cells_per_scope = 1 + DERIVEDS; // source + one output cell per derived
        assert_eq!(
            settled_count(),
            baseline_signals + SCOPES * cells_per_scope,
            "every scope minted its source + derived output cells"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            baseline_comps + SCOPES * (DERIVEDS + EFFECTS),
            "2000 computations are live"
        );
        assert_eq!(
            SignalRuntime::scope_count(),
            baseline_scopes + SCOPES,
            "100 scopes are live"
        );

        // Storm the scopes down in a scrambled order (77 is coprime with 100).
        let order = scrambled(SCOPES, 77);
        let mut slots: Vec<Option<SignalScope>> = scopes.into_iter().map(Some).collect();
        for (n, &idx) in order.iter().enumerate() {
            slots[idx] = None;
            if n % 25 == 24 {
                SignalRuntime::flush();
            }
        }
        drop(slots);
        SignalRuntime::flush();

        assert_eq!(
            SignalRuntime::computation_count(),
            baseline_comps + SCOPES * DERIVEDS,
            "the scope sweep disposed every persisted EFFECT (1000) and left \
             every DERIVED whose output handle escaped (1000). A derived is a \
             UNIT owned by its `Signal<T>` handle (F-B, card B) — sweeping its \
             recompute here while `escaped_deriveds` still holds the cell is \
             the tear that produces 1000 readable, permanently-frozen signals."
        );
        assert_eq!(
            SignalRuntime::scope_count(),
            baseline_scopes,
            "no scope cell survived the storm"
        );
        assert_eq!(
            settled_count(),
            baseline_signals + SCOPES * cells_per_scope,
            "scopes own COMPUTATIONS, never cells — every escaped handle's cell survives"
        );
        // Escaped handles are still READABLE (the v1 dropped-scope panic class
        // is unrepresentable), and still WRITABLE.
        assert_eq!(
            escaped_sources[7].get(),
            7,
            "an escaped source reads post-scope-drop"
        );
        escaped_sources[7].set(4242);
        SignalRuntime::flush();
        assert_eq!(escaped_sources[7].peek(), 4242);
        // Its derived is ALIVE — the escaped handle owns the whole unit, and
        // the recompute's captured `src` clone keeps it working after the
        // minting scope is gone (F-B, card B). A scope-swept recompute would
        // leave this reading the pre-storm 7 forever, with no diagnostic.
        assert_eq!(
            escaped_deriveds[7 * DERIVEDS].peek(),
            4242,
            "an escaped derived keeps TRACKING across its scope's teardown — \
             `7` here means the storm left 1000 silently-frozen survivors"
        );

        escaped_sources.clear();
        escaped_deriveds.clear();
        assert_eq!(
            settled_count(),
            baseline_signals,
            "post-storm counts are flat"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            baseline_comps,
            "…and unit ownership is not a leak: dropping the escaped handles \
             retires all 1000 surviving recomputes with their output cells"
        );

        let elapsed = started.elapsed();
        assert!(
            elapsed < SOAK_WALL_CEILING,
            "the scope storm took {elapsed:?} (> {SOAK_WALL_CEILING:?})"
        );
    });
}

// =========================================================================
// 5. The lingering-handle hazard, demonstrated POSITIVELY.
// =========================================================================

#[test]
fn s5_forgotten_registry_clone_pins_exactly_one_cell_until_removed() {
    on_main(|| {
        // Warm-up: force the lazily-allocated thread-local default scope into
        // existence BEFORE the baseline, so its legitimate one-time mint lands
        // in the baseline rather than reading as a +1 scope leak (the shape
        // `LeakCheck`'s own rustdoc prescribes `warm_up` for).
        {
            let warm = Signal::new(0_u32);
            drop(warm);
        }
        let base = LeakSnapshot::settled();

        // The V2 liveness footgun: a long-lived registry keeps a clone the
        // author meant to be transient.
        let mut registry: Vec<Signal<u32>> = Vec::new();
        {
            let transient = Signal::new(9_u32);
            registry.push(transient.clone());
            drop(transient);
        }
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            base.signals + 1,
            "the forgotten clone pins EXACTLY one cell — not zero (premature \
             reclaim behind a live handle) and not more"
        );

        // Churn hard AROUND the pinned cell: 2000 unrelated mint/drop cycles
        // plus flushes must neither reclaim it nor pile up beside it.
        for i in 0..2000_u32 {
            let noise = Signal::new(i);
            drop(noise);
            if i % 250 == 249 {
                registry[0].set(i);
                SignalRuntime::flush();
                assert_eq!(
                    SignalRuntime::signal_count(),
                    base.signals + 1,
                    "the pin is still exactly +1 after {} noise cycles",
                    i + 1
                );
            }
        }
        assert_eq!(
            registry[0].peek(),
            1999,
            "the pinned cell survived readable"
        );

        // Removing the lingering clone releases it — the fix, pinned.
        registry.clear();
        base.assert_flat_since();
        assert_eq!(
            SignalRuntime::signal_count(),
            base.signals,
            "removing the registry entry reclaims the pinned cell"
        );
    });
}

// =========================================================================
// 6. Alternating drain/flush storm is idempotent.
// =========================================================================

#[test]
fn s6_alternating_drain_flush_storm_is_idempotent() {
    on_main(|| {
        let baseline = settled_count();
        let baseline_comps = SignalRuntime::computation_count();

        // A live, subscribed graph so the storm is pumping something real. It
        // lives in an EXPLICIT scope: a default-scope `derived`/`effect` is
        // never disposed, and its captured handles would co-own `src` forever
        // (correct, but it would make "teardown is flat" untestable here).
        let scope = SignalScope::new();
        let src = Signal::new(1_i32);
        let ran = Rc::new(Cell::new(0_u32));
        let (doubled, watcher) = scope.run(|| {
            let doubled = derived({
                let src = src.clone();
                move || src.get() * 2
            });
            let watcher = guarded_effect({
                let doubled = doubled.clone();
                let ran = Rc::clone(&ran);
                move || {
                    let _ = doubled.get();
                    ran.set(ran.get() + 1);
                }
            });
            (doubled, watcher)
        });
        SignalRuntime::flush();
        let settled = SignalRuntime::signal_count();
        let settled_comps = SignalRuntime::computation_count();
        let runs_after_settle = ran.get();

        for i in 0..200 {
            if i % 2 == 0 {
                SignalRuntime::drain_graveyard();
            } else {
                SignalRuntime::flush();
            }
            assert_eq!(
                SignalRuntime::signal_count(),
                settled,
                "pump iteration {i} changed the cell population"
            );
            assert_eq!(
                SignalRuntime::computation_count(),
                settled_comps,
                "pump iteration {i} changed the computation population"
            );
            assert!(
                !SignalRuntime::has_pending(),
                "pump iteration {i} manufactured pending work out of nothing"
            );
        }
        assert_eq!(
            ran.get(),
            runs_after_settle,
            "200 alternating drain/flush calls with no writes re-ran the effect ZERO times"
        );

        // Computations CO-OWN the cells their closures captured: dropping the
        // user's `src` handle while a live derived + effect still hold clones
        // must NOT reclaim it.
        drop(src);
        assert_eq!(
            settled_count(),
            settled,
            "the live derived's captured clone co-owns `src` — dropping the \
             user handle reclaims nothing"
        );

        drop(watcher);
        drop(scope);
        drop(doubled);
        assert_eq!(settled_count(), baseline, "teardown is flat");
        assert_eq!(SignalRuntime::computation_count(), baseline_comps);
    });
}

// =========================================================================
// 7. Wake-channel hygiene — a written-then-orphaned signal leaves no residue.
// =========================================================================

#[test]
fn s7_orphaned_dirty_signals_never_accumulate_or_wedge_has_pending() {
    on_main(|| {
        SignalRuntime::flush();
        let baseline = settled_count();
        assert!(
            !SignalRuntime::has_pending(),
            "precondition: quiescent runtime"
        );

        // Write-then-orphan, 500 times, WITHOUT a flush: each `set` enqueues the
        // key on `dirty_signals`, and each drop orphans the cell before anything
        // drains it. A dirty key whose cell is gone is un-drainable: it would
        // keep `has_pending()` true forever (a `Soon`-wake busy-spin) and grow
        // the queue without bound.
        for i in 0..500_i32 {
            let s = Signal::new(i);
            s.set(i * 2);
            assert!(
                SignalRuntime::has_pending(),
                "the write registered as pending"
            );
            drop(s);
            SignalRuntime::drain_graveyard();
            assert!(
                !SignalRuntime::has_pending(),
                "iteration {i}: reclaiming the orphan scrubbed its dirty-queue entry"
            );
            assert!(
                SignalRuntime::dirty_signals_detail_for_test().is_empty(),
                "iteration {i}: the dirty queue is empty, not merely 'not pending'"
            );
        }
        assert_eq!(
            settled_count(),
            baseline,
            "500 write-then-orphan cycles are flat"
        );
    });
}

// =========================================================================
// 8. Mid-flight reclaim — last handles released from INSIDE a flush.
// =========================================================================

#[test]
fn s8_last_handles_released_inside_a_flush_reclaim_at_that_flushs_drain() {
    on_main(|| {
        const ROUNDS: u32 = 200;
        const PER_ROUND: usize = 4;
        let baseline = settled_count();

        let trigger = Signal::new(0_u32);
        let stash: Rc<RefCell<Vec<Signal<u64>>>> = Rc::new(RefCell::new(Vec::new()));

        // The effect releases the last handle to PER_ROUND cells while the
        // flush is in flight — the graveyard push happens under the flush, and
        // the flush's own terminal drain must collect it in the SAME call.
        let sweeper = guarded_effect({
            let trigger = trigger.clone();
            let stash = Rc::clone(&stash);
            move || {
                let _ = trigger.get();
                stash.borrow_mut().clear();
            }
        });
        SignalRuntime::flush();
        let with_trigger = settled_count();
        assert_eq!(with_trigger, baseline + 1, "only the trigger cell is live");

        for round in 1..=ROUNDS {
            for j in 0..PER_ROUND {
                stash
                    .borrow_mut()
                    .push(Signal::new(round as u64 * 10 + j as u64));
            }
            assert_eq!(
                SignalRuntime::signal_count(),
                baseline + 1 + PER_ROUND,
                "round {round}: the transient cells are live pre-flush"
            );
            trigger.set(round);
            SignalRuntime::flush();
            assert_eq!(
                SignalRuntime::signal_count(),
                baseline + 1,
                "round {round}: cells orphaned INSIDE the flush were reclaimed by \
                 that same flush's terminal drain — no explicit drain needed"
            );
        }

        drop(sweeper);
        drop(trigger);
        assert_eq!(
            settled_count(),
            baseline,
            "flat after {ROUNDS} mid-flight rounds"
        );
    });
}

// =========================================================================
// 9. Re-entrant `drain_graveyard()` from inside an effect body.
// =========================================================================

#[test]
fn s9_reentrant_drain_from_inside_an_effect_body_is_safe_and_immediate() {
    on_main(|| {
        const ROUNDS: u32 = 100;
        let baseline = settled_count();

        let trigger = Signal::new(0_u32);
        let stash: Rc<RefCell<Vec<Signal<u64>>>> = Rc::new(RefCell::new(Vec::new()));
        // What the effect OBSERVED right after its own re-entrant drain.
        let observed = Rc::new(Cell::new(usize::MAX));

        let sweeper = guarded_effect({
            let trigger = trigger.clone();
            let stash = Rc::clone(&stash);
            let observed = Rc::clone(&observed);
            move || {
                let _ = trigger.get();
                stash.borrow_mut().clear();
                // Re-entrant drain: called from user code executing UNDER
                // `flush_graph`. The token drop is a pure TLS push and the drain
                // takes its own borrows, so nothing may deadlock or double-free.
                SignalRuntime::drain_graveyard();
                observed.set(SignalRuntime::signal_count());
            }
        });
        SignalRuntime::flush();
        assert_eq!(settled_count(), baseline + 1);

        for round in 1..=ROUNDS {
            for j in 0..3_u64 {
                stash.borrow_mut().push(Signal::new(round as u64 + j));
            }
            trigger.set(round);
            SignalRuntime::flush();
            assert_eq!(
                observed.get(),
                baseline + 1,
                "round {round}: the in-effect drain reclaimed the just-orphaned \
                 cells IMMEDIATELY — the effect body observed only the trigger left"
            );
            assert_eq!(SignalRuntime::signal_count(), baseline + 1);
        }

        drop(sweeper);
        drop(trigger);
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// 10. A derived whose OUTPUT handle was dropped, hammered with writes.
// =========================================================================

#[test]
fn s10_derived_with_reclaimed_output_survives_a_thousand_write_flush_rounds() {
    on_main(|| {
        const ROUNDS: i32 = 1000;
        let baseline = settled_count();
        let baseline_comps = SignalRuntime::computation_count();

        let src = Signal::new(0_i32);
        let scope = SignalScope::new();
        scope.run(|| {
            // The handle owns the derived as a UNIT — output cell AND
            // recompute computation. Dropping it queues the pair; the drain
            // retires both, dirty or not, and the (still-held) scope keeps
            // only a backstop registration over an already-dead key.
            let d = derived({
                let src = src.clone();
                move || src.get() * 3
            });
            drop(d);
        });
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "the orphaned derived-output cell was reclaimed; only `src` remains"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            baseline_comps,
            "the derived COMPUTATION retired with its cell — the handle owned \
             the pair; the scope holds only a no-op backstop registration"
        );

        // Hammer it. The retired derived must stay retired: no flush may
        // panic, resurrect either slot, or leave pending residue behind.
        for i in 1..=ROUNDS {
            src.set(i);
            SignalRuntime::flush();
            assert_eq!(
                SignalRuntime::signal_count(),
                baseline + 1,
                "round {i}: the dead output cell was not resurrected"
            );
        }
        assert!(!SignalRuntime::has_pending(), "the write storm converged");
        assert_eq!(src.peek(), ROUNDS);

        drop(scope);
        drop(src);
        assert_eq!(settled_count(), baseline, "flat");
        assert_eq!(SignalRuntime::computation_count(), baseline_comps);
    });
}

// =========================================================================
// 11. A large weak registry never extends a cell's lifetime.
// =========================================================================

#[test]
fn s11_two_thousand_weak_handles_never_extend_cell_lifetimes() {
    on_main(|| {
        const N: usize = 2000;
        let baseline = settled_count();

        // The sanctioned registry shape: hold WEAK handles. Under churn the
        // registry grows without bound while the CELL population must not.
        let mut registry = Vec::with_capacity(N);
        for i in 0..N {
            let s = Signal::new(i as u32);
            registry.push(s.downgrade());
            assert!(
                registry[i].upgrade().is_some(),
                "iteration {i}: upgrade works while the owner lives"
            );
            drop(s);
            assert!(
                registry[i].upgrade().is_none(),
                "iteration {i}: upgrade is None the INSTANT the last owner drops \
                 (pre-drain), not merely after reclaim"
            );
            if i % 200 == 199 {
                SignalRuntime::flush();
                assert_eq!(
                    SignalRuntime::signal_count(),
                    baseline,
                    "after {} weak registrations the cell count is still flat",
                    i + 1
                );
            }
        }

        assert_eq!(registry.len(), N, "the registry itself did grow");
        assert!(
            registry.iter().all(|w| w.upgrade().is_none()),
            "every weak handle in a {N}-entry registry is dead"
        );
        assert_eq!(settled_count(), baseline, "a weak registry pins nothing");
        drop(registry);
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// 12. Leak-sentinel truthfulness under churn (V2 reclaim vs. a v1 premise).
// =========================================================================

#[test]
fn s12_leak_sentinel_does_not_report_reclaimed_default_scope_mints_as_live() {
    on_main(|| {
        let baseline = settled_count();
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        leak_sentinel::set_threshold_for_test(50);
        leak_sentinel::begin_capture_for_test();

        // 200 mints from ONE default-scope call site, each fully reclaimed
        // before the next. Under V2 a default-scope cell is NOT immortal — the
        // handle owns it — so this site leaks nothing and the runtime's own
        // leak diagnostic must not claim otherwise.
        for i in 0..200_i32 {
            let s = Signal::new(i);
            assert_eq!(s.peek(), i);
            drop(s);
            SignalRuntime::drain_graveyard();
        }
        assert_eq!(
            settled_count(),
            baseline,
            "ground truth: the graph holds ZERO cells from this site"
        );

        let warnings = leak_sentinel::take_captured_warnings_for_test();
        let live_here: usize = leak_sentinel::site_table()
            .into_iter()
            .filter(|r| {
                r.file.ends_with("adv_6/adv_v2_soak_stress.rs") && r.kind == MintKind::Signal
            })
            .map(|r| r.live_count)
            .sum();

        assert_eq!(
            live_here, 0,
            "the sentinel's `live_count` must agree with `signal_count()` \
             (ground truth: 0 live cells from this site). It is a monotonic MINT \
             counter with no reclaim-side decrement, so under V2 — where a \
             default-scope cell is owned by its handle, not immortal — it \
             reports pure churn as a leak. Warnings it emitted: {warnings:?}"
        );
        assert!(
            warnings.is_empty(),
            "the sentinel emitted a leak warning for a site that leaked nothing \
             (threshold 50, 200 fully-reclaimed mints): {warnings:?}"
        );

        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
    });
}
