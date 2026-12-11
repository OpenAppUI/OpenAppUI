//! SPEC — Cross-round runaway reactivity is DELIBERATELY classified as a
//! "cycle" — P4.14.1 deliverable #5. **GREEN today (intended-behavior pin).**
//!
//! **What this pins (ARCH §4.3 runaway-reactivity classification).** The
//! cycle-detection paragraph at `docs/ARCHITECTURE.md` §4.3 (the
//! "Cycle detection" paragraph, line 1653) is BINDING: the per-computation
//! iteration cap "is a runaway guard, not a pure cycle oracle", and it
//! fires in exactly two situations — "a genuine dynamic cycle, or an
//! acyclic effect cascade more than `FLUSH_ITER_CAP` rounds deep (each
//! round's effect writes re-dirtying the same computation). The second is
//! **deliberately classified as runaway reactivity** and handled
//! identically … the debug report says \"cycle detected\" in both
//! situations (the message text is test-pinned)." This file is the
//! permanent test for that SECOND situation, and it asserts the genuine
//! production observable: the cap TRIPS and the debug report carries the
//! pinned "cycle detected" substring.
//!
//! **This is the CROSS-ROUND route — NOT the §4.6 S4-G2 deviation.**
//! Do NOT mistake this for the open within-round S4-G2 bug
//! (`docs/ARCHITECTURE.md` §4.6, line 1707). The §4.6 deviation requires
//! BOTH (a) slot reuse breaking creation-order ≈ dependency-order AND (b)
//! multi-length paths to a shared node — a *within-round* convergence that
//! the P4.14.2 fix (Kahn-ordered deriveds within a round) eliminates. THIS
//! witness is a different beast: a *cross-round* acyclic effect cascade
//! (the Part-2 review counterexample, `docs/ARCHITECTURE_S4_DRAFT_REVIEW.md`
//! Part 2 §1d, line 680). `iter_count` is reset once per FLUSH
//! (`graph.rs:339-341`) and NEVER across write rounds, so a computation
//! re-dirtied once per round for > `FLUSH_ITER_CAP` rounds trips the guard
//! — and that is *correct per spec*. The §4.5 intended fix explicitly
//! "keep[s] per-computation re-run metering unchanged", so the P4.14.2
//! Kahn-ordering work does NOT and MUST NOT change this outcome.
//!
//! **DELIBERATE CLASSIFICATION — DO NOT "FIX" THIS GREEN→RED.** A future
//! maker landing P4.14.2 (or any flush rework) might see "an acyclic graph
//! reports a cycle" and reach for a fix. That would be a SPEC VIOLATION:
//! §4.3 mandates this classification, and the cap-boundary tests
//! (`spec_flush-cycles_cap_boundary_*`) pin the same boundary. Do NOT
//! relax the cap, do NOT special-case effect chains, do NOT make this test
//! pass-without-tripping. If the cap ever stops firing here, the change
//! has broken the §4.3 runaway guard.
//!
//! **The construction (Part-2 §1d, scaled past the cap).** Effects
//! `E1..E9` where `E_i` reads `s_i` and writes `s_{i+1}`, plus ONE derived
//! `d` reading `s1..s10`. A single `s1.set(..)` + `flush()` drives the
//! cascade: each effect write starts a fresh write round, and in each round
//! the derived `d` is re-dirtied (it reads the just-written `s_i`) and
//! re-runs — bumping its `iter_count` by one PER round. After more than
//! `FLUSH_ITER_CAP = 8` rounds, `d`'s `iter_count` exceeds the cap and the
//! derived arm (`graph.rs:395-397`) returns `CycleHit { node: d }`. The
//! graph is fully ACYCLIC — no effect or derived reads a signal it writes —
//! yet the runaway guard fires by design. This holds REGARDLESS of
//! within-round derived scheduling (creation order, slotmap order, or the
//! P4.14.2 Kahn order), because the metering is cross-round.
//!
//! **Band-aid-immunity (AP#15).** The load-bearing observable is the
//! PRODUCTION cap-trip: in debug, `flush()` `panic!`s with the
//! "cycle detected" report (`runtime.rs:160-166`); we drive the real
//! `SignalRuntime::flush()` path and assert it panicked with that
//! substring. We additionally pin that the derived `d` actually RE-RAN
//! across rounds the full `FLUSH_ITER_CAP` budget — via a real
//! `Rc<RefCell<Vec<_>>>` spy cloned OUT of the flush closure so it survives
//! the unwind — so the test cannot be band-aided by a guard that trips on a
//! single no-op run. No return-value / trace / proxy is asserted. The
//! release twin asserts the same cascade terminates (breaks at the cap, no
//! panic) with the derived having re-run that same bounded budget.
//!
//! **Why the derived ran EXACTLY `FLUSH_ITER_CAP` (=8) times, not 9.** The
//! cap is bump-then-check (`graph.rs:395-397`): `iter_count += 1; if
//! iter_count > 8 { return CycleHit }`, and the `return` precedes the
//! `run_computation` call (`graph.rs:401`). So the derived body executes
//! for `iter_count` 1..=8 (8 runs) and on the 9th outer round the bump to 9
//! trips BEFORE the body runs. The panic's "re-run depth 9" is the
//! `iter_count` at the trip; the body ran 8 times. This matches the
//! `spec_flush-cycles_cap_boundary_*` witnesses' exact-`CAP` series.
//!
//! **AP#9 mutation note — the concrete mutation that flips this RED.**
//! This test is GREEN because the cross-round runaway TRIPS the cap. It
//! flips RED under any mutation that stops the guard from firing on this
//! acyclic cascade:
//!   - Remove the cap check on the derived arm (delete `graph.rs:396-398`,
//!     `if cell.iter_count > FLUSH_ITER_CAP { return CycleHit … }`) — the
//!     flush would loop to convergence instead of tripping; debug no longer
//!     panics → the `panicked` assert turns RED.
//!   - Reset `iter_count` per-ROUND instead of per-FLUSH (move the
//!     `cell.iter_count = 0` reset at `graph.rs:339-341` inside the outer
//!     `loop` at `graph.rs:345`) — cross-round metering vanishes, the
//!     cascade converges, no trip → RED. (This is the seductive "fix" a
//!     future maker must NOT apply; it would silently retire the §4.3
//!     runaway classification.)
//!   - Raise `FLUSH_ITER_CAP` (`graph.rs:109`) above the cascade depth
//!     (e.g. to 100) — 9 rounds no longer exceed the cap, the cascade
//!     converges, no trip → RED. (The release twin's `>` bound also moves.)
//! Each of these is exactly a change that would WRONGLY un-classify runaway
//! reactivity, so the RED flip is the intended alarm.
//!
//! **AP#18 revert-replay note.** This is an intended-behavior GREEN pin,
//! not a RED witness; there is no wiring to revert. The companion P4.14.2
//! fix (Kahn-ordered within-round derived scheduling) must keep this GREEN
//! by construction — reverting *that* fix must NOT change this test's
//! outcome. If P4.14.2 ever turns this RED, P4.14.2 has overreached past
//! its within-round mandate into the cross-round metering it promised to
//! leave unchanged.
//!
//! **Classification.** GREEN-coverage — pure tests-only addition; no src
//! change. Registry: `docs/build/phase4.14/INDEX.md`.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.
//! (`assert_main_thread` pins a process-global `OnceLock<ThreadId>` to the
//! first runtime-touching thread, so every runtime-touching closure routes
//! through one persistent worker thread.)

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// `FLUSH_ITER_CAP` mirror (`graph.rs:109`). The derived `d` is re-dirtied
/// once per write round; the cascade below drives strictly MORE than
/// `CAP_MIRROR` rounds, so `d`'s `iter_count` overruns the cap and the
/// runaway guard fires.
const CAP_MIRROR: usize = 8;

/// Number of effects in the chain (`E1..E9`). The chain is `s1 → … → s10`,
/// so a single `s1.set` drives 9 write rounds — strictly more than
/// `CAP_MIRROR = 8` — and the per-round-re-dirtied derived overruns the cap.
const CHAIN_EFFECTS: usize = 9;

/// Builds the acyclic cross-round cascade and triggers it, returning the
/// per-round re-run series of the derived `d` (cloned OUT of the flush
/// closure so it survives a debug unwind) and, in debug, whether `flush()`
/// panicked plus the panic message.
///
/// Construction: signals `s[0..=CHAIN_EFFECTS]` (i.e. `s1..s10`); effects
/// `E_i` reads `s[i-1]` and writes `s[i]` for `i in 1..=CHAIN_EFFECTS`; one
/// derived `d` reads ALL signals so every round's write re-dirties it. The
/// graph is acyclic: no computation reads a signal it writes.
#[cfg(debug_assertions)]
#[test]
fn cross_round_acyclic_effect_chain_trips_runaway_guard_debug() {
    let (derived_runs, panicked, msg) = on_main(|| {
        let scope = SignalScope::new();
        // The REAL observable: each derived recompute pushes the value it
        // computed. Cloned out of the flush closure so it survives unwind.
        let d_runs: Rc<RefCell<Vec<i64>>> = Rc::new(RefCell::new(Vec::new()));
        let d_runs_out = Rc::clone(&d_runs);

        let (panicked, msg) = scope.run(|| {
            // s1..s10  →  indices 0..=CHAIN_EFFECTS.
            let sigs: Vec<Signal<i64>> = (0..=CHAIN_EFFECTS).map(|_| Signal::new(0_i64)).collect();

            // Derived d reads EVERY signal — so every round's effect write
            // re-dirties it. Acyclic: d writes nothing.
            let sigs_for_d = sigs.clone();
            let d_spy = Rc::clone(&d_runs);
            // `_d` is a `Copy` `Signal`, owned by the scope; the `derived()`
            // call is what wires it into the graph (we never read its
            // output — the spy is the observable).
            let _d = derived(move || {
                let sum: i64 = sigs_for_d.iter().map(|s| s.get()).sum();
                d_spy.borrow_mut().push(sum);
                sum
            });

            // Effects E1..E9: E_i reads s_{i-1}, writes s_i. Each write
            // starts a fresh round (and re-dirties d). Acyclic: E_i never
            // reads s_i, so no effect reads a signal it writes.
            let mut effects = Vec::new();
            for i in 1..=CHAIN_EFFECTS {
                let read = sigs[i - 1].clone();
                let write = sigs[i].clone();
                effects.push(guarded_effect(move || {
                    let v = read.get();
                    // Propagate the cascade one hop. Unconditional so the
                    // chain always advances a round.
                    write.set(v + 1);
                }));
            }

            // Drop the registration-run records (each derived/effect runs
            // once at creation).
            d_runs.borrow_mut().clear();

            // One source write lights the fuse: s1.set drives the whole
            // s1→…→s10 cascade across 9 rounds in a single flush.
            sigs[0].set(1);

            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            let msg = caught.as_ref().err().map(|e| {
                e.downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default()
            });
            // Keep effects alive until after the flush. (`d` is a `Copy`
            // `Signal`, owned by the scope — no explicit keep-alive needed.)
            drop(effects);
            (caught.is_err(), msg)
        });

        let series = d_runs_out.borrow().clone();
        (series, panicked, msg)
    });

    // LOAD-BEARING (production observable): the runaway guard TRIPPED — the
    // debug flush panicked. This is the §4.3 deliberate classification of a
    // cross-round acyclic effect cascade as "runaway reactivity".
    assert!(
        panicked,
        "RUNAWAY CLASSIFICATION (debug): an ACYCLIC E1..E9 effect chain \
         driving > FLUSH_ITER_CAP write rounds MUST trip the runaway guard \
         and panic (ARCH §4.3 'deliberately classified as runaway \
         reactivity'). It did NOT panic — the cap stopped firing on this \
         cascade. Derived re-ran {} times: {derived_runs:?}. \
         DO NOT 'fix' this by relaxing the cap — see file rustdoc.",
        derived_runs.len()
    );
    // LOAD-BEARING: the pinned diagnostic text (§4.3 'the message text is
    // test-pinned'; produced at runtime.rs:160-166).
    assert!(
        msg.as_deref().unwrap_or("").contains("cycle detected"),
        "RUNAWAY CLASSIFICATION (debug): the cap-trip panic MUST carry the \
         pinned \"cycle detected\" diagnostic (handled identically to a \
         genuine cycle per §4.3); got {:?}.",
        msg
    );
    // LOAD-BEARING (band-aid-immunity): the derived genuinely RE-RAN across
    // rounds the full cap budget — proving this is a real cross-round
    // overrun, not a single no-op run that trips a broken guard. The
    // derived runs once per round and is bump-then-checked (graph.rs:395),
    // so the body executes EXACTLY CAP_MIRROR times before the 9th-round
    // bump trips (see rustdoc "Why the derived ran EXACTLY ..."). A guard
    // that fired on a single run (band-aid) would record 1 here → RED.
    assert_eq!(
        derived_runs.len(),
        CAP_MIRROR,
        "RUNAWAY CLASSIFICATION (debug, band-aid-immune): the derived MUST \
         have re-run EXACTLY FLUSH_ITER_CAP = {CAP_MIRROR} times \
         (once per write round, bump-then-check) before the cross-round \
         overrun trips the guard on the 9th round — proving a genuine \
         multi-round cascade, not a single-run false trip. Observed {} \
         recomputes: {derived_runs:?}.",
        derived_runs.len()
    );
}

/// RELEASE twin — the same acyclic cross-round cascade TERMINATES (breaks
/// at the cap, no panic) with the derived having re-run > `FLUSH_ITER_CAP`
/// times. Mirror of the debug arm; cfg-mutually-exclusive with it.
#[cfg(not(debug_assertions))]
#[test]
fn cross_round_acyclic_effect_chain_trips_runaway_guard_release() {
    let derived_runs = on_main(|| {
        let scope = SignalScope::new();
        let d_runs: Rc<RefCell<Vec<i64>>> = Rc::new(RefCell::new(Vec::new()));
        let d_runs_out = Rc::clone(&d_runs);

        scope.run(|| {
            let sigs: Vec<Signal<i64>> = (0..=CHAIN_EFFECTS).map(|_| Signal::new(0_i64)).collect();

            let sigs_for_d = sigs.clone();
            let d_spy = Rc::clone(&d_runs);
            let _d = derived(move || {
                let sum: i64 = sigs_for_d.iter().map(|s| s.get()).sum();
                d_spy.borrow_mut().push(sum);
                sum
            });

            let mut effects = Vec::new();
            for i in 1..=CHAIN_EFFECTS {
                // V2: `Signal<T>` is an OWNING `Rc` handle, not `Copy` —
                // indexing a `Vec<Signal<_>>` cannot move the element out, so
                // each captured handle is cloned. (The debug twin above was
                // migrated at the V2 token redesign; this release arm was not,
                // and it is the third target that kept the release test
                // profile from compiling.)
                let read = sigs[i - 1].clone();
                let write = sigs[i].clone();
                effects.push(guarded_effect(move || {
                    let v = read.get();
                    write.set(v + 1);
                }));
            }

            d_runs.borrow_mut().clear();
            sigs[0].set(1);
            // Release: the guard breaks the flush at the cap (no panic).
            SignalRuntime::flush();
            // Keep effects alive until after the flush.
            drop(effects);
        });

        d_runs_out.borrow().clone()
    });

    // LOAD-BEARING: the cascade TERMINATED (the cap broke the flush; a
    // missing cap would diverge/hang). The derived re-ran EXACTLY cap times
    // before the break — the cross-round overrun is real.
    assert_eq!(
        derived_runs.len(),
        CAP_MIRROR,
        "RUNAWAY CLASSIFICATION (release): the acyclic cross-round cascade \
         MUST terminate at the cap with the derived having re-run EXACTLY \
         FLUSH_ITER_CAP = {CAP_MIRROR} times. Observed {} recomputes: \
         {derived_runs:?}. (No panic in release; the guard breaks the \
         flush.) DO NOT 'fix' this classification — see file rustdoc.",
        derived_runs.len()
    );
}
