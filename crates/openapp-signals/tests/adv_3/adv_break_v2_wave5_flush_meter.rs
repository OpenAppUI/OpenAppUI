//! ADVERSARIAL BREAK-IT suite, WAVE 5 — **the reworked flush meter and the
//! per-window paint discharge** (fix `3ec60e179`), plus the **unmetered
//! new-work** hole wave 4 measured but never filed.
//!
//! Wave 2 found two defects on this surface and `3ec60e179` fixed both:
//!
//! * **N1** — a reentrant `flush()` called from a computation body zeroed the
//!   very re-run meter that was supposed to stop it. Fixed by a thread-local
//!   nesting depth (`graph.rs::FLUSH_DEPTH` / `FlushDepthGuard`) so step (1)'s
//!   `iter_count` reset runs in the **outermost** flush only.
//! * **N5** — one window's flush discarded every other window's owed paint.
//!   Fixed by `SignalRuntime::flush_for(owner)`, which removes only `owner`'s
//!   entry from `PENDING_PAINT_OWNERS` and **re-raises** the global
//!   `Graph::pending_paint` flag when a mark owed to a different window
//!   survived.
//!
//! The claims under attack, quoted from the code and docs the fix shipped:
//!
//! 1. ARCH §4.3, *The meter spans reentrant flushes*: "The per-computation
//!    re-run counters are therefore reset by the **outermost** flush only: a
//!    nested flush inherits the enclosing flush's meter instead of zeroing
//!    it." Read together with §4.3's cycle classification — the cap fires
//!    when a computation "exceeds the iteration cap of re-runs **without
//!    quiescing**", and "in exactly two situations: a genuine dynamic cycle,
//!    or an acyclic effect cascade more than `FLUSH_ITER_CAP` rounds deep".
//! 2. ARCH §4.3 again: the cap "is a **runaway guard**, not a pure cycle
//!    oracle", and S4-G3 promises **bounded work** per flush.
//! 3. `runtime.rs`, `PENDING_PAINT_OWNERS` rustdoc: "A surviving entry
//!    **cannot** busy-spin the `NextWake` gate: `SignalRuntime::has_pending`
//!    reads ONLY the global `Graph::pending_paint` flag, **which every flush
//!    still clears unconditionally**".
//! 4. `runtime.rs`, `flush_serving` in-source invariant: "`pending_paint ==
//!    true` must NEVER coexist with both an empty `PENDING_PAINT_OWNERS` AND
//!    a cleared broadcast bit (that would busy-spin …)".
//!
//! **What wave 5 found.**
//!
//! * `w1` — claim 1 over-reaches. The meter now spans reentrant flushes that
//!   **fully converged**. Nine `set` + nested-`flush()` pairs inside one
//!   effect body — the graph measurably quiescent (`has_pending() == false`)
//!   after every one of them — hard-panic "cycle detected … exceeded
//!   iteration cap 8" on a two-node acyclic graph. The identical nine pairs
//!   run at top level are fine. N1 traded "a real cycle is not reported" for
//!   "a non-cycle IS reported"; the defect moved rather than died.
//! * `w2` — claim 2 is false in the direction that matters. A flush whose
//!   work is always **new** is metered by nothing at all: a self-replicating
//!   generation (each re-run mints a fresh source + fresh computation) runs
//!   **300 same-frame effect→write→effect hops with `catch_msg(flush)`
//!   returning `None`** — no cap trip, no report, no log. Every newborn
//!   computation starts at `iter_count = 0` and `flush_graph`'s outer `loop`
//!   has no round counter. Unbounded, this is a silent frame-thread hang.
//!   `3ec60e179`'s outermost-only change moves this not at all: the count is
//!   identical when the same walker runs inside a nested flush.
//! * `w3` — claim 3 is false as written. `flush_for` clears the global flag
//!   in `flush_graph` and then **re-raises** it (`runtime.rs:299`) whenever
//!   any other owner's entry survives, so a paint owed to a window that never
//!   draws pins `has_pending()` at `true` forever — 64 flushes, still `true`,
//!   with no reclamation path in the window-attributed API. That is exactly
//!   the busy-spin the doctrine says cannot happen.
//! * `w4` — claim 4 is violated by the fix's own re-raise. A **nested**
//!   `flush_for(B)` (the flush is documented-reentrant) re-raises
//!   `pending_paint` because A's mark is still in the set; the enclosing
//!   `flush_for(A)` then removes A, finds the set empty and does not clear
//!   the flag it never set. The run ends in the state the source says must
//!   never exist. Pre-fix (wholesale clear, no re-raise) this state was
//!   unreachable.
//!
//! Six green pins record attacks that FAILED — including the one this wave
//! was pointed at hardest: the new `FlushDepthGuard` is genuinely panic-safe,
//! and a nested flush that unwinds does **not** strand the depth counter
//! (`g1`). Deep nesting still reports a genuine cycle (`g2`); the per-window
//! discharge converges (`g3`, `g6`); the window-agnostic `flush()` still
//! drains a stranded set (`g4`); a top-level flush still resets the meter
//! after a nested flush consumed budget (`g5`).
//!
//! Deliberately NOT re-reported (waves 1-4): the nested-flush cap defeat
//! itself, the pending-paint clobber, the cap trip leaving the graph
//! non-quiescent, the 17-link pure-derived false trip, paint marked inside a
//! flush losing attribution, and the owner-less widget subscription index.

#![forbid(unsafe_code)]
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). This file's
// witnesses that read a `#[cfg(debug_assertions)]` diagnostic are gated to the
// debug profile (each with its reason at the site), and they take their
// helpers, fixture types and imports with them. Those are dead in RELEASE and
// only in RELEASE — the allow is cfg'd so the debug build, where the tests
// actually run, still reports an unused helper as the mistake it would be.
#![cfg_attr(not(debug_assertions), allow(dead_code, unused_imports))]

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{
    derived, guarded_effect, EffectHandle, Signal, SignalRuntime, WakeWindowScope,
};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

/// (signal cells, computation cells) AFTER a graveyard drain.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// Run `f` with the panic hook muted; return the panic message if it panicked.
fn catch_msg<F: FnOnce()>(f: F) -> Option<String> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    match r {
        Ok(()) => None,
        Err(p) => Some(
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_else(|| "<non-string panic>".to_string()),
        ),
    }
}

/// Opaque window tokens. The signals layer treats these as bare `u64`s, so a
/// test may name any window it likes.
const WIN_A: u64 = 0xA1;
const WIN_B: u64 = 0xB2;
const WIN_C: u64 = 0xC3;
/// A window that owes a paint and never draws (closed before its first frame,
/// or an owner scope entered for a window whose runtime is already gone).
const GHOST: u64 = 0x6057;

// #########################################################################
// RED WITNESSES
// #########################################################################

// =========================================================================
// W1 — the re-run meter must not accumulate across a nested flush that
//      CONVERGED.
// =========================================================================
//
// `3ec60e179` made step (1)'s `iter_count` reset outermost-only
// (graph.rs:906-910) so a cyclic body that re-enters `flush()` can no longer
// zero its own meter. The reset boundary it chose is "outermost flush entry".
// The boundary ARCH §4.3 actually specifies is QUIESCENCE: the cap fires when
// a computation "exceeds the iteration cap of re-runs *without quiescing*",
// and it is documented to fire "in exactly two situations: a genuine dynamic
// cycle, or an acyclic effect cascade more than FLUSH_ITER_CAP rounds deep".
//
// Those two boundaries are not the same. A reentrant flush that CONVERGES is
// a quiescence point — the enclosing flush's own spec witness
// `spec_flush-cycles_nested_flush_inner_drains_outer_sees_quiescent` is named
// for exactly that. But the meter keeps counting straight through it, so a
// body that legitimately pumps the graph — apply a model row, settle, apply
// the next — burns one unit of a DIFFERENT computation's cycle budget per
// pump. Nine pumps and an innocent two-node acyclic graph is reported as a
// cycle.
//
// The test records `has_pending()` after every nested flush, so the claim
// "the graph was fully quiescent between every one of these re-runs" is
// measured, not asserted by hand-waving.
//
// CONTROL. The identical nine `set` + `flush()` pairs, over an identical
// source/derived pair, executed at TOP LEVEL. Same graph shape, same source
// values, same number of re-runs of the derived — and no panic. The ONLY
// difference is whether the pumping loop happens to sit inside an effect
// body, which is a property of the caller, not of the graph.
//
// Consequence. Debug builds hard-panic (a crash) with a "cycle detected"
// report naming a computation that is not in a cycle — the developer is sent
// hunting a cycle that does not exist. Release builds abandon the flush at
// the trip (`FlushOutcome::CycleHit` returns from the middle of `flush_graph`)
// and `log::error!`, so the remaining dirty work of that frame is silently
// dropped: lost updates and a frozen view, from code that was correct before
// this fix landed. N1 turned "a real cycle is not reported" into "a non-cycle
// IS reported" — the defect was displaced, not closed.
#[test]
fn w1_the_rerun_meter_must_not_accumulate_across_a_nested_flush_that_converged() {
    on_main(|| {
        let base = settled();

        // ---- CONTROL: nine pump steps at TOP LEVEL. -------------------
        let ctrl_row = Signal::new(0_i32);
        let ctrl_view = {
            let row = ctrl_row.clone();
            derived(move || row.get() * 2)
        };
        let mut ctrl_panics: Vec<String> = Vec::new();
        for i in 1..=9_i32 {
            let row = ctrl_row.clone();
            if let Some(m) = catch_msg(move || {
                row.set(i);
                SignalRuntime::flush();
            }) {
                ctrl_panics.push(m);
            }
        }
        assert!(
            ctrl_panics.is_empty(),
            "CONTROL BROKEN: nine top-level `set` + `flush()` pumps over a \
             two-node acyclic graph panicked: {ctrl_panics:?}. The control \
             arm must be clean for the nested arm below to mean anything."
        );
        assert_eq!(
            ctrl_view.get(),
            18,
            "CONTROL BROKEN: the derived did not converge to 9 * 2."
        );

        // ---- The same nine pumps, from inside an effect body. ---------
        let row = Signal::new(0_i32);
        let view = {
            let row = row.clone();
            derived(move || row.get() * 2)
        };
        // Measured quiescence after each nested flush.
        let quiescent: Rc<RefCell<Vec<bool>>> = Rc::new(RefCell::new(Vec::new()));
        let trigger = Signal::new(0_i32);
        let _pump = {
            let (trigger, row) = (trigger.clone(), row.clone());
            let quiescent = Rc::clone(&quiescent);
            guarded_effect(move || {
                // Skip the registration run; only the flush-driven re-run
                // pumps.
                if trigger.get() == 0 {
                    return;
                }
                for i in 1..=9_i32 {
                    row.set(i);
                    // A reentrant flush. Documented-legal: the crate ships
                    // two `spec_flush-cycles_nested_flush_*` witnesses for
                    // precisely this.
                    SignalRuntime::flush();
                    // ... and it CONVERGED. Record it.
                    quiescent.borrow_mut().push(!SignalRuntime::has_pending());
                }
            })
        };

        trigger.set(1);
        let outcome = catch_msg(SignalRuntime::flush);

        let q = quiescent.borrow().clone();
        assert!(
            q.iter().all(|ok| *ok),
            "PRECONDITION BROKEN: at least one nested flush did NOT leave the \
             graph quiescent, so this test is not measuring what it claims. \
             has_pending() after each nested flush: {q:?}"
        );

        assert!(
            outcome.is_none(),
            "openapp-signals reports a CYCLE on an acyclic graph that quiesced \
             between every re-run.\n\
             \n\
             MECHANISM. `3ec60e179` moved step (1)'s `iter_count` reset behind \
             the outermost-flush test (graph.rs:906-910, gated by \
             `FlushDepthGuard::enter`, graph.rs:884). The reset boundary is now \
             *outermost flush entry*. ARCH §4.3's boundary is QUIESCENCE — the \
             cap fires when a computation exceeds the cap of re-runs \"without \
             quiescing\", \"in exactly two situations: a genuine dynamic cycle, \
             or an acyclic effect cascade more than FLUSH_ITER_CAP rounds \
             deep\". Here neither holds: the graph is a two-node acyclic pair \
             (`row` -> `view`), and this test MEASURED `has_pending() == false` \
             after every single nested flush ({q:?}). The derived re-ran nine \
             times across nine fully-converged drains, `iter_count` climbed \
             1..9 because nothing reset it, and the 9th bump tripped \
             `FLUSH_ITER_CAP = 8` at graph.rs:1052.\n\
             \n\
             CONTROL. The identical nine `set` + `flush()` pairs over an \
             identical source/derived pair, run at TOP LEVEL, are clean and \
             converge to 18. Only the caller's nesting differs.\n\
             \n\
             CONSEQUENCE. Debug builds crash with \"cycle detected\" naming a \
             computation that is not in a cycle, sending the developer after a \
             cycle that does not exist. Release builds return \
             `FlushOutcome::CycleHit` from the middle of `flush_graph`, \
             ABANDONING the rest of the frame's dirty work — silent lost \
             updates and a frozen view. Any body that legitimately pumps the \
             graph (apply a model row, settle, apply the next; a modal that \
             drains; a synchronous \"settle\" helper) is affected, and the code \
             was correct before this fix landed. N1's defect was DISPLACED, \
             not closed: \"a real cycle is not reported\" became \"a non-cycle \
             IS reported\".\n\
             \n\
             SUGGESTED FIX. Make the reset boundary quiescence, not nesting \
             depth: when a flush (at ANY depth) observes convergence in \
             `flush_graph`'s outer loop, zero the `iter_count` of every \
             computation it re-ran before returning. That keeps N1 closed (a \
             cyclic body's nested flush never converges, so it never \
             discharges the budget) while a converging nested flush hands the \
             budget back. Panic message was: {outcome:?}"
        );

        drop((ctrl_row, ctrl_view, row, view, trigger, _pump));
        assert_eq!(
            settled(),
            base,
            "leak: the graph did not return to its baseline cell counts"
        );
    });
}

// =========================================================================
// W2 — a flush whose work is always NEW must still be bounded.
// =========================================================================
//
// ARCH §4.3 promises the cap "is a **runaway guard**, not a pure cycle
// oracle", and "the cap meters every computation, not only effect-driven
// rounds"; S4-G3 promises **bounded work** within one flush.
//
// The meter is `ComputationCell::iter_count`, bumped per re-run of an
// EXISTING computation (graph.rs:1051, graph.rs:1101). `flush_graph`'s outer
// `loop` (graph.rs:908) has NO round counter, and a computation created
// during the flush starts at `iter_count = 0` — step (1)'s reset has already
// run, and `3ec60e179` did not add one anywhere else. So the crate meters
// RE-RUNS and never meters NEW WORK.
//
// The shape below is a recursive model walker expressed reactively: every
// re-run mints a fresh source signal plus a fresh computation over it and
// writes the source, scheduling the newborn into the SAME flush. Each hop is
// a genuine same-frame effect -> write -> effect hop; each newborn's
// `iter_count` reaches exactly 1. The walker is artificially capped at
// `LIMIT` generations so the test terminates and can MEASURE the absence of
// a cap: a real one (a tree walker that mints per-node reactive state, a
// paginator that mints a signal per fetched page) has no such bound and hangs
// the frame thread with no panic, no log and no diagnostic.
//
// CONTROL. The IDENTICAL hop count routed through ONE reused computation — a
// single effect that reads and re-writes its own counter. Same 300 same-frame
// hops, same write pattern; it trips at re-run 9 with the documented report.
// The only difference is whether the work is new, which is precisely the
// dimension the meter is blind to.
//
// The second arm answers the brief's question about `3ec60e179` directly: the
// same walker run inside a NESTED flush (where the outermost-only reset does
// not run at all) completes exactly the same number of hops. The fix did not
// touch this hole in either direction.
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail, CORRECTED by its
// verifier). The three REPORT assertions here — and only those three — are
// debug-only: they read the ARCH §4.3 cap/round-budget PANIC (a `panic!` in
// debug, a bare `log::error!` + return in release, so `catch_msg(flush)` is
// `None` there by construction). They are gated per-ASSERTION.
//
// The first commit of this classification gated the WHOLE test with the reason
// "the observable below is the ARCH §4.3 cap/round-budget REPORT". That was not
// true of every observable: the MEASUREMENT arm (`flat_hops < LIMIT &&
// nested_hops < LIMIT`) counts this test's own nursery hops, has no profile
// dependence, and is the corpus's only pin that the round budget is INHERITED
// by a NESTED flush rather than refilled — the N1 property applied to rounds.
// Whole-test gating silently retired it from the profile that ships. The
// RELEASE side of the report is pinned by
// `harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs` and by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[test]
fn w2_a_flush_whose_work_is_always_new_must_still_hit_the_runaway_cap() {
    // Generations of self-replicating reactive state. Kept alive in a nursery
    // so nothing is reclaimed mid-flush; dropped at the end of the test.
    struct Nursery {
        keep: RefCell<Vec<(Signal<i32>, EffectHandle)>>,
        hops: Cell<usize>,
        limit: usize,
    }

    fn spawn_generation(nursery: &Rc<Nursery>) {
        let src = Signal::new(0_i32);
        let handle = {
            let src_read = src.clone();
            let nursery = Rc::clone(nursery);
            let registration_run = Cell::new(true);
            guarded_effect(move || {
                // Subscribe.
                let _ = src_read.get();
                if registration_run.get() {
                    registration_run.set(false);
                    return;
                }
                nursery.hops.set(nursery.hops.get() + 1);
                if nursery.hops.get() < nursery.limit {
                    spawn_generation(&nursery);
                }
            })
        };
        nursery.keep.borrow_mut().push((src.clone(), handle));
        // Schedule the newborn's first REAL run into the flush that is
        // currently running (or into the next one, for the seed).
        src.set(1);
    }

    fn run_walker(limit: usize, nested: bool) -> (usize, Option<String>) {
        let nursery = Rc::new(Nursery {
            keep: RefCell::new(Vec::new()),
            hops: Cell::new(0),
            limit,
        });

        let outcome = if nested {
            // Drive the walker from inside an effect body, so its flush is a
            // NESTED one and step (1)'s outermost-only reset never runs for
            // it.
            let gate = Signal::new(0_i32);
            let driver = {
                let gate = gate.clone();
                let nursery = Rc::clone(&nursery);
                guarded_effect(move || {
                    if gate.get() == 0 {
                        return;
                    }
                    spawn_generation(&nursery);
                    SignalRuntime::flush();
                })
            };
            gate.set(1);
            let msg = catch_msg(SignalRuntime::flush);
            drop((gate, driver));
            msg
        } else {
            spawn_generation(&nursery);
            catch_msg(SignalRuntime::flush)
        };

        let hops = nursery.hops.get();
        nursery.keep.borrow_mut().clear();
        (hops, outcome)
    }

    on_main(|| {
        const LIMIT: usize = 300;

        // ---- CONTROL: the same hop count through ONE computation. -----
        let ctrl_counter = Signal::new(0_i32);
        let _ctrl = {
            let counter = ctrl_counter.clone();
            guarded_effect(move || {
                let v = counter.get();
                if (v as usize) < LIMIT {
                    counter.set(v + 1);
                }
            })
        };
        let ctrl_outcome = catch_msg(SignalRuntime::flush);
        // DEBUG-ONLY: reads the cap PANIC, absent in release by construction.
        #[cfg(not(debug_assertions))]
        let _ = &ctrl_outcome;
        #[cfg(debug_assertions)]
        assert!(
            ctrl_outcome
                .as_deref()
                .is_some_and(|m| m.contains("cycle detected")),
            "CONTROL BROKEN: {LIMIT} same-frame hops through ONE reused \
             computation must trip the documented runaway cap. Got: \
             {ctrl_outcome:?}"
        );
        drop((ctrl_counter, _ctrl));
        // The cap trip leaves the graph non-quiescent (wave-4 w3, not
        // re-reported here); scrub it so the arms below start clean.
        let _ = catch_msg(SignalRuntime::flush);
        SignalRuntime::drain_graveyard();

        // ---- ARM 1: the walker, from a top-level (outermost) flush. ---
        let (flat_hops, flat_outcome) = run_walker(LIMIT, false);

        // ---- ARM 2: the same walker, from a NESTED flush. -------------
        SignalRuntime::drain_graveyard();
        let (nested_hops, nested_outcome) = run_walker(LIMIT, true);

        // REWRITTEN 2026-07-28 (open-ledger card 3), together with the
        // headline assertion below. The original pin here was
        // `assert_eq!(flat_hops, nested_hops)` — a MEASUREMENT that the
        // outermost-only `iter_count` reset made no difference to UNMETERED
        // new work. New work is now metered, by a per-flush ROUND budget that
        // (like `iter_count`) is owned by the outermost flush and inherited by
        // nested ones, so the nested arm spends one round on the driver effect
        // before the walker starts and legitimately completes one hop fewer.
        // Equality was only ever evidence about a non-fix; what the finding
        // actually demands is that BOTH arms be stopped, and stopped by the
        // crate rather than by the test's own limit. That is strictly
        // stronger, and it still fails if the budget is removed from either
        // the outermost or the nested path.
        // The two outcome messages are read only by the gated assertions;
        // bind them away in release so the split costs no `unused` warning.
        #[cfg(not(debug_assertions))]
        let _ = (&flat_outcome, &nested_outcome);
        // PROFILE-INDEPENDENT — counts this test's own nursery hops.
        assert!(
            flat_hops < LIMIT && nested_hops < LIMIT,
            "MEASUREMENT: BOTH arms must be stopped by the crate's own runaway \
             budget, not by the test's artificial {LIMIT}-generation limit — \
             including the NESTED arm, where the budget must be INHERITED \
             rather than refilled (the N1 property, applied to rounds). \
             flat={flat_hops}, nested={nested_hops}."
        );
        // DEBUG-ONLY: reads the cap PANIC.
        #[cfg(debug_assertions)]
        assert!(
            nested_outcome.is_some(),
            "MEASUREMENT: the nested arm must report its runaway too; a \
             runaway body that re-enters `flush()` must not be able to refill \
             its own budget. Got {nested_outcome:?}."
        );

        // REWRITTEN 2026-07-28 (open-ledger card 3). The original predicate
        // was `m.contains("cycle detected")`. RC-3's runaway is NOT a cycle —
        // no computation re-runs at all, every round's work is brand new — so
        // reporting it under the cycle report's text would be a lie, and the
        // fix gives it its own house-style diagnostic instead. The predicate
        // is re-pinned on that diagnostic AND on the fact it exists to convey
        // (the round budget), which is strictly more specific than the
        // original substring: the old text is produced by the per-computation
        // cap this shape structurally cannot trip, so a regression that
        // re-blinds the flush to new work cannot satisfy it.
        // DEBUG-ONLY: reads the cap PANIC's text.
        #[cfg(debug_assertions)]
        assert!(
            flat_outcome.as_deref().is_some_and(|m| {
                m.contains("openapp-signals: RUNAWAY FLUSH") && m.contains("round")
            }),
            "openapp-signals meters RE-RUNS and never meters NEW WORK: a flush \
             ran {flat_hops} same-frame effect -> write -> effect hops with no \
             cap trip, no cycle report and no log ({flat_outcome:?}).\n\
             \n\
             MECHANISM. The only runaway meter is `ComputationCell::iter_count` \
             (graph.rs:105), bumped per re-run of an EXISTING computation \
             (graph.rs:1051 for deriveds, graph.rs:1101 for effects). \
             `flush_graph`'s outer `loop` (graph.rs:908) has no round counter \
             of its own, and a computation minted DURING the flush starts at \
             `iter_count = 0` because step (1)'s reset (graph.rs:906) has \
             already run. A body that mints a fresh source plus a fresh \
             computation on every re-run therefore presents the scheduler with \
             an unbounded supply of nodes whose meter never leaves 1. Wave 4's \
             green pin g2 pinned that mid-flush mints are ranked and converge \
             in the same flush; this is that mechanism turned into a runaway.\n\
             \n\
             CONTROL. The IDENTICAL {LIMIT} same-frame hops routed through ONE \
             reused computation trip the cap at re-run 9 with the documented \
             report. The only difference is whether the work is new.\n\
             \n\
             MEASUREMENT OF THE FIX. Running the same walker inside a NESTED \
             flush — where `3ec60e179`'s outermost-only reset does not run at \
             all — completes exactly the same {nested_hops} hops \
             ({nested_outcome:?}). The fix moves this not at all.\n\
             \n\
             CONSEQUENCE. This test only terminates because the walker is \
             artificially capped at {LIMIT} generations. The real shape — a \
             recursive model walker that mints per-node reactive state, a \
             paginator that mints a signal per fetched page, a tree view that \
             builds a derived per expanded row — has no such cap and HANGS the \
             frame thread inside `flush_graph` with no panic, no `log::error!` \
             and no diagnostic. The window stops painting and stops responding \
             to input; ARCH §4.3's \"runaway guard\" and S4-G3's \"bounded \
             work\" both fail exactly where they are needed most.\n\
             \n\
             SUGGESTED FIX. Meter the FLUSH, not only the computation: keep a \
             per-outermost-flush round counter in `flush_graph`'s outer loop \
             (and in the (2c) inner loop) and report a runaway once it exceeds \
             a bound derived from the graph size at flush entry — e.g. \
             `FLUSH_ITER_CAP * computations_at_entry`. That bounds new work and \
             cyclic work with one mechanism, and it reuses the existing \
             `FlushOutcome::CycleHit` reporting path."
        );
    });
}

// =========================================================================
// W3 — the pending-paint gate must be self-draining.
// =========================================================================
//
// `PENDING_PAINT_OWNERS`' rustdoc, written by `3ec60e179`, stated flatly:
//
//     "A surviving entry cannot busy-spin the `NextWake` gate:
//      `SignalRuntime::has_pending` reads ONLY the global
//      `Graph::pending_paint` flag, which every flush still clears
//      unconditionally"
//
// `flush_for` did not clear it unconditionally. `flush_graph` clears it at
// step (1) and `flush_serving` then RE-RAISES it whenever any entry other
// than the flushing window's survived — and NOTHING in the window-attributed
// API ever removed such an entry. A paint owed to a window that never draws
// (a window closed before its first frame with no `forget_owner`
// scrub, an owner scope entered for a window whose runtime is already gone, or
// any `mark_pending_paint_for` with a token no window will ever flush)
// therefore pinned `has_pending()` at `true` FOREVER, with
// `owner_has_pending_paint` false for every LIVE window so nothing ever drew
// to drain it — a full core and the battery, silently — and the set itself
// grew one entry per such window for the life of the thread.
//
// # AP#18 REWRITE — why the original arm's `still_pinned == 0` is NOT the
// # contract, and what replaced it
//
// The witness as first written demanded the gate fall on the FIRST foreign
// flush after the ghost mark. That is unsatisfiable together with `g3` in this
// same file, which is the N5 fix itself:
//
//   * `g3`, immediately after `mark_pending_paint_for(A/B/C)`, runs
//     `flush_for(B)` and requires `has_pending() == true` — A and C have never
//     flushed, and their marks MUST hold the gate up so the host still fans a
//     wake out to them.
//   * the original arm, immediately after a ghost mark, ran `flush_for(WIN_A)`
//     and required `has_pending() == false` — the ghost has never flushed
//     either.
//
// At the instant each assertion is taken the two states are identical in every
// dimension this layer can observe: one surviving entry whose owner has never
// flushed, one foreign flush just served. The only two discriminators that
// exist are (i) how many times the FLUSHING owner had flushed before, and
// (ii) which of the two mark entry points was used — and both are unsound as
// eviction rules. (i) evicts an idle-but-live window's freshly owed paint the
// moment a busy sibling draws, which IS N5 (a lost frame). (ii) would make the
// ambient `mark_pending_paint()` weaker than the explicit
// `mark_pending_paint_for()`, and the ambient path is the production widget
// path (`Runtime::mark_paint_dirty` under the window's `WakeWindowScope`), so
// it would lose real frames. Both of the original SUGGESTED FIXes fail for the
// same reason: the age/epoch one leaves this arm red for any bound `g3`
// tolerates, and "re-raise only for an owner that has flushed since it was
// marked" breaks `g3` outright.
//
// So the contract the fix blesses is BOUNDEDNESS, not immediacy, and this
// witness now pins it from both sides — which is strictly more than the
// original asserted, because the original had no lower-bound arm at all:
//
//   1. CONTROL — a window that DOES draw converges in one flush (the N5 fix).
//   2. LOWER BOUND — a mark for a window that has not drawn yet SURVIVES a
//      busy sibling's flushes for a real grace period. This is the arm that
//      keeps the eviction from re-opening N5, and it is the one a maker
//      tempted to "fix" the upper bound by shortening the grace to zero trips.
//   3. UPPER BOUND — the entry IS shed and the gate DOES fall, after a finite
//      number of foreign flushes. "Forever" is the defect; any finite bound
//      inside the window below is the fix.
//   4. NO UNBOUNDED GROWTH — 512 ghost marks do not survive 512 foreign
//      flushes (unchanged from the original arm).
//
// The bound itself is deliberately NOT pinned to the exact constant
// (`PENDING_PAINT_OWNER_STRIKE_CAP`): pinning a tunable is the
// encode-the-implementation anti-pattern. The arms bracket it instead.
#[test]
fn w3_a_paint_owed_to_a_window_that_never_draws_must_not_pin_the_wake_gate() {
    /// The grace an unserviced mark must AT LEAST get, in foreign flushes.
    /// Anything shorter starts eating live windows' owed paints (N5).
    const MIN_GRACE: usize = 32;
    /// The horizon by which it must be gone. Anything longer is the busy-spin.
    const MAX_HORIZON: usize = 4096;

    on_main(|| {
        let base = settled();
        // Start from a clean gate.
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "PRECONDITION BROKEN: the wake gate was not clean at test start."
        );

        // ---- CONTROL: a window that draws converges in one flush. -----
        SignalRuntime::mark_pending_paint_for(WIN_A);
        assert!(
            SignalRuntime::has_pending(),
            "CONTROL BROKEN: marking a paint did not raise the wake gate."
        );
        SignalRuntime::flush_for(WIN_A);
        assert!(
            !SignalRuntime::has_pending(),
            "CONTROL BROKEN: a window that flushes its OWN mark must leave the \
             wake gate down. This is the N5 fix working; without it the arms \
             below are not about a defect."
        );

        // ---- The owed paint nobody will ever discharge. ---------------
        {
            // The auto-attribution path: a bare `mark_pending_paint()` inside
            // a wake-owner scope. In production this is `dispatch_event`
            // fired for a window whose runtime has already gone away.
            let _scope = WakeWindowScope::enter(GHOST);
            SignalRuntime::mark_pending_paint();
        }
        assert!(
            SignalRuntime::owner_has_pending_paint(GHOST) && SignalRuntime::has_pending(),
            "PRECONDITION BROKEN: the ghost mark was not recorded at all."
        );

        // The live window keeps drawing. Record the frame at which the gate
        // finally falls, and the frame at which the ghost's entry is shed.
        let mut gate_fell_at: Option<usize> = None;
        let mut entry_shed_at: Option<usize> = None;
        for frame in 1..=MAX_HORIZON {
            SignalRuntime::flush_for(WIN_A);
            if gate_fell_at.is_none() && !SignalRuntime::has_pending() {
                gate_fell_at = Some(frame);
            }
            if entry_shed_at.is_none() && !SignalRuntime::owner_has_pending_paint(GHOST) {
                entry_shed_at = Some(frame);
            }
            if gate_fell_at.is_some() && entry_shed_at.is_some() {
                break;
            }
        }

        // ---- (2) LOWER BOUND — the eviction must not BE N5. -----------
        assert!(
            gate_fell_at.is_none_or(|f| f > MIN_GRACE)
                && entry_shed_at.is_none_or(|f| f > MIN_GRACE),
            "THE PENDING-PAINT EVICTION IS TOO EAGER — it discards an owed \
             paint before the host can service it, which is finding N5 all \
             over again (a LOST frame, this time caused by the reclamation \
             rather than by a wholesale clear). A mark whose owner has not \
             drawn YET is indistinguishable at this layer from one whose \
             owner never will, so the grace period is the ONLY thing \
             protecting a live-but-idle window: an entry marked at frame 0 \
             must still be owed after {MIN_GRACE} frame drains served by a \
             busy sibling. Measured: the gate fell at frame {gate_fell_at:?} \
             and the entry was shed at frame {entry_shed_at:?}. `g3` in this \
             file pins the same property at N = 2; this arm is the deep form."
        );

        // ---- (3) UPPER BOUND — but it must happen. --------------------
        assert!(
            gate_fell_at.is_some() && entry_shed_at.is_some(),
            "THE `NextWake` GATE IS PINNED FOREVER by a paint owed to a window \
             that never draws — {MAX_HORIZON} frame drains by a LIVE window, \
             with zero new work in the graph, and the gate never fell \
             (gate_fell_at={gate_fell_at:?}, entry_shed_at={entry_shed_at:?}).\n\
             \n\
             MECHANISM. `flush_for` removes ONLY the flushing window's own \
             entry, and `flush_serving` re-raises the global \
             `Graph::pending_paint` flag whenever any other entry survived. \
             In the window-attributed API — the only one `3ec60e179` leaves a \
             multi-window host using — nothing else ever removed an entry, so \
             `PENDING_PAINT_OWNERS` was a one-way set and its residual was a \
             one-way gate.\n\
             \n\
             CONTROL. A window that DOES draw converges in exactly one \
             `flush_for` and the gate goes down (asserted above), so this is a \
             reclamation hole, not the intended semantics.\n\
             \n\
             CONSEQUENCE. `has_pending()` is the `NextWake` schedule gate; \
             while true the event loop schedules `Soon` and never parks, and \
             `owner_has_pending_paint` is false for every LIVE window so \
             nothing ever draws to drain it. That is a full core and the \
             battery for the life of the process. Before `3ec60e179` any \
             flush drained the set and the state self-healed in one frame; \
             the window-agnostic `flush()` is exactly what that fix rewired \
             every per-window drain AWAY from, so a multi-window host has no \
             path back.\n\
             \n\
             FIX. The set must shed a mark its owner never claims — an \
             age/strike column on `PENDING_PAINT_OWNERS`, charged per foreign \
             `flush_for` and evicted at a bound that is comfortably longer \
             than any host's wake latency (so the arm above stays green) and \
             finite (so this one does)."
        );

        // ---- (4) the set must not grow without bound. -----------------
        for ghost in 0..512_u64 {
            SignalRuntime::mark_pending_paint_for(0xDEAD_0000 + ghost);
        }
        for _ in 0..MAX_HORIZON {
            SignalRuntime::flush_for(WIN_A);
        }
        let survivors = (0..512_u64)
            .filter(|g| SignalRuntime::owner_has_pending_paint(0xDEAD_0000 + g))
            .count();

        // Leave the process clean for the assertion machinery.
        SignalRuntime::flush();

        assert_eq!(
            survivors, 0,
            "`PENDING_PAINT_OWNERS` grows without bound: 512 marks for windows \
             that never draw all survived {MAX_HORIZON} `flush_for` calls by a \
             live window ({survivors} survivors). One stranded entry per \
             never-drawn or unscrubbed window accumulates for the life of the \
             thread, and each one keeps the residual re-raise firing."
        );

        assert_eq!(
            settled(),
            base,
            "leak: the graph did not return to its baseline cell counts"
        );
    });
}

// =========================================================================
// W4 — a nested `flush_for` must not leave the forbidden busy-spin state.
// =========================================================================
//
// `flush_serving`'s own comment (runtime.rs:262-267) states the invariant
// absolutely:
//
//     "`pending_paint == true` must NEVER coexist with both an empty
//      `PENDING_PAINT_OWNERS` AND a cleared broadcast bit (that would
//      busy-spin: the unchanged `has_pending()` NextWake gate keeps
//      scheduling `Soon` while `owner_has_pending_paint` returns false for
//      every window, so no window ever draws to drain it)."
//
// The fix's own re-raise breaks it, using nothing but the reentrancy the
// crate documents and ships spec witnesses for:
//
//   1. window A owes a paint; A's runtime runs `flush_for(A)`;
//   2. during that flush an effect drives window B's runtime — a timer tick,
//      `advance_intervals_at`, which `3ec60e179` itself rewired to
//      `flush_for(B)`;
//   3. the NESTED `flush_for(B)` removes B (absent), sees A's entry survive,
//      and re-raises `pending_paint` (runtime.rs:299);
//   4. the enclosing `flush_for(A)` then removes A, finds the set EMPTY, and
//      takes the `survivors == false` branch — which does nothing, because
//      the flag it would have cleared was already cleared by its own
//      `flush_graph` before the nested flush re-raised it.
//
// Final state: `pending_paint == true`, owner set empty, broadcast clear.
//
// CONTROL. The identical graph and the identical marks with the nested
// `flush_for` removed from the effect body end in the consistent state.
//
// Consequence. Exactly the busy-spin the comment names, reached without any
// window teardown and without any mis-use: `has_pending()` true, every
// `owner_has_pending_paint` false, so `about_to_wait` schedules `Soon`, no
// window is put in the redraw fan-out, no frame runs, and nothing clears the
// flag. Pre-fix this state was unreachable through flushes: the wholesale
// clear never re-raised anything.
#[test]
fn w4_a_nested_flush_for_must_not_leave_pending_paint_over_an_empty_owner_set() {
    fn run(nest: bool) -> (bool, bool, bool) {
        SignalRuntime::flush();
        let gate = Signal::new(0_i32);
        let driver = {
            let gate = gate.clone();
            guarded_effect(move || {
                if gate.get() == 0 {
                    return;
                }
                if nest {
                    // Window B's runtime drains inside window A's flush.
                    SignalRuntime::flush_for(WIN_B);
                }
            })
        };

        SignalRuntime::mark_pending_paint_for(WIN_A);
        gate.set(1);
        SignalRuntime::flush_for(WIN_A);

        let global = SignalRuntime::has_pending_paint();
        let a = SignalRuntime::owner_has_pending_paint(WIN_A);
        let b = SignalRuntime::owner_has_pending_paint(WIN_B);
        drop((gate, driver));
        SignalRuntime::flush();
        (global, a, b)
    }

    on_main(|| {
        let base = settled();

        // ---- CONTROL: same shape, no nested flush. --------------------
        let (ctrl_global, ctrl_a, ctrl_b) = run(false);
        assert!(
            !ctrl_global && !ctrl_a && !ctrl_b,
            "CONTROL BROKEN: without the nested flush, window A's own \
             `flush_for(A)` must leave the global flag down and no owner \
             owing. Got global={ctrl_global}, A={ctrl_a}, B={ctrl_b}."
        );

        // ---- The nested arm. ------------------------------------------
        let (global, a, b) = run(true);
        assert!(
            !global || a || b,
            "`flush_for` leaves the state its own source says must NEVER \
             exist: `pending_paint == true` (global={global}) with an EMPTY \
             owner set (A={a}, B={b}) and a cleared broadcast bit.\n\
             \n\
             MECHANISM. `flush_serving`'s comment (runtime.rs:262-267) forbids \
             this state by name as a busy-spin. `3ec60e179`'s lockstep restore \
             (runtime.rs:299) creates it through the reentrancy the crate \
             documents and ships two `spec_flush-cycles_nested_flush_*` \
             witnesses for: window A's `flush_for(A)` runs an effect that \
             drives window B's runtime (`advance_intervals_at`, which this very \
             commit rewired to `flush_for(B)`); the NESTED `flush_for(B)` sees \
             A's entry survive and re-raises `pending_paint`; the enclosing \
             `flush_for(A)` then removes A, finds the set empty, takes the \
             `survivors == false` branch — which does NOTHING, because its own \
             `flush_graph` already cleared the flag at graph.rs:905, before the \
             nested flush re-raised it.\n\
             \n\
             CONTROL. The identical graph and identical marks with the nested \
             `flush_for` removed end consistent (global=false, no owner \
             owing), so this is the nesting, not the marks.\n\
             \n\
             CONSEQUENCE. `has_pending()` is true, every \
             `owner_has_pending_paint` is false, so `about_to_wait` schedules \
             `Soon` while no window is put in the redraw fan-out — no frame \
             runs, and nothing clears the flag. This is a REGRESSION: pre-fix \
             the wholesale clear never re-raised anything, so a flush could not \
             produce this state.\n\
             \n\
             SUGGESTED FIX. Do the owner-set bookkeeping BEFORE `flush_graph`, \
             or make the `survivors == false` branch explicit — write \
             `rt.graph.borrow_mut().pending_paint = survivors;` instead of \
             `if survivors {{ ... = true }}`, so an emptied set forces the flag \
             DOWN regardless of what a nested flush did to it in between."
        );

        assert_eq!(
            settled(),
            base,
            "leak: the graph did not return to its baseline cell counts"
        );
    });
}

// #########################################################################
// GREEN PINS — attacks that FAILED. Keep them: they are the regression pins
// and the evidence the surface was actually attacked.
// #########################################################################

// =========================================================================
// G1 — the new flush-depth counter survives a panic-unwind out of a NESTED
//      flush.
// =========================================================================
//
// This was the wave's headline hypothesis: `3ec60e179` introduced new mutable
// thread-local state (`FLUSH_DEPTH`) into a function the crate documents as
// reentrant. If a panic unwound out of a nested flush and left the counter
// above zero, every later top-level flush would believe itself nested, never
// reset the meter, and a healthy graph would false-trip the cap within nine
// frames.
//
// It holds. `FlushDepthGuard` (graph.rs:869-902) is a real RAII token created
// before any fallible work in `flush_graph`, and its `Drop` runs on the
// unwind path. This test detonates a panic INSIDE a nested flush — the
// panicking body runs from the nested `flush_graph`'s own effect phase, so the
// unwind passes through BOTH depth guards — and then runs 40 ordinary
// top-level flushes over a live derived. A stranded counter would trip the cap
// on frame 9.
#[test]
fn g1_a_panic_unwinding_out_of_a_nested_flush_does_not_strand_the_flush_depth() {
    on_main(|| {
        let base = settled();

        let src = Signal::new(0_i32);
        let view = {
            let src = src.clone();
            derived(move || src.get() + 1)
        };

        // The bomb: an effect that panics, reachable ONLY from a nested flush.
        let fuse = Signal::new(0_i32);
        let _bomb = {
            let fuse = fuse.clone();
            guarded_effect(move || {
                if fuse.get() == 0 {
                    return;
                }
                panic!("adv-w5 bomb");
            })
        };
        // The detonator: lights the fuse and then nests a flush, so the bomb
        // runs inside the NESTED `flush_graph`.
        let plunger = Signal::new(0_i32);
        let _det = {
            let (plunger, fuse) = (plunger.clone(), fuse.clone());
            guarded_effect(move || {
                if plunger.get() == 0 {
                    return;
                }
                fuse.set(1);
                SignalRuntime::flush();
            })
        };

        plunger.set(1);
        let boom = catch_msg(SignalRuntime::flush);
        assert!(
            boom.as_deref().is_some_and(|m| m.contains("adv-w5 bomb")),
            "PRECONDITION BROKEN: the panic did not come from the bomb inside \
             the nested flush. Got: {boom:?}"
        );

        // 40 ordinary top-level frames over a live derived. With a stranded
        // depth counter the meter would never reset and frame 9 would trip.
        let mut trips: Vec<(i32, String)> = Vec::new();
        for i in 1..=40_i32 {
            let src = src.clone();
            if let Some(m) = catch_msg(move || {
                src.set(i);
                SignalRuntime::flush();
            }) {
                trips.push((i, m));
            }
        }
        assert!(
            trips.is_empty(),
            "the flush-depth counter was stranded by a panic-unwind out of a \
             nested flush: ordinary top-level flushes stopped resetting the \
             re-run meter and a healthy graph false-tripped the cap. First \
             trips: {trips:?}"
        );
        assert_eq!(
            view.get(),
            41,
            "the derived must still track its source after the unwind."
        );

        drop((src, view, fuse, plunger, _bomb, _det));
        assert_eq!(
            settled(),
            base,
            "leak: the graph did not return to its baseline cell counts"
        );
    });
}

// =========================================================================
// G2 — a genuine cycle three flush levels down is still REPORTED.
// =========================================================================
//
// N1's whole point is that the meter must survive nesting. This pins the
// strongest form of that: a self-writing effect reached through TWO nested
// flushes (a nested flush that itself nests). Pre-fix this recursed without
// bound; post-fix the documented report fires, and the report reaches the
// caller through all three levels.
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail, CORRECTED by its
// verifier). Only the REPORT assertion is debug-only (the cap is a `panic!` in
// debug and a bare `log::error!` + return in release, so `catch_msg(flush)` is
// `None` there by construction); it is gated per-ASSERTION. The baseline
// assertion is a LEAK property over `settled()` — cell counts, no profile
// dependence — and it is what makes "a cycle three flush levels deep leaves no
// residue" pinned in the profile that ships. The RELEASE side of the report is
// pinned by
// `harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs` and by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[test]
fn g2_a_cycle_three_flush_levels_deep_is_still_reported() {
    on_main(|| {
        let base = settled();

        let a = Signal::new(0_i32);
        let b = Signal::new(0_i32);
        let c = Signal::new(0_i32);
        let d = Signal::new(0_i32);

        // Level 3: the genuine cycle (reads and writes its own `d`).
        let _lvl3 = {
            let (c, d) = (c.clone(), d.clone());
            guarded_effect(move || {
                if c.get() == 0 {
                    return;
                }
                let v = d.get();
                d.set(v + 1);
            })
        };
        // Level 2: nests a flush that reaches level 3.
        let _lvl2 = {
            let (b, c) = (b.clone(), c.clone());
            guarded_effect(move || {
                if b.get() == 0 {
                    return;
                }
                c.set(1);
                SignalRuntime::flush();
            })
        };
        // Level 1: nests a flush that reaches level 2.
        let _lvl1 = {
            let (a, b) = (a.clone(), b.clone());
            guarded_effect(move || {
                if a.get() == 0 {
                    return;
                }
                b.set(1);
                SignalRuntime::flush();
            })
        };

        a.set(1);
        let report = catch_msg(SignalRuntime::flush);
        // DEBUG-ONLY: reads the cap PANIC's text.
        #[cfg(not(debug_assertions))]
        let _ = &report;
        #[cfg(debug_assertions)]
        assert!(
            report.as_deref().is_some_and(
                |m| m.contains("cycle detected") && m.contains("exceeded iteration cap")
            ),
            "a genuine cycle reached through TWO nested flushes must still \
             produce the documented ARCH §4.3 cycle report rather than \
             recursing without bound. Got: {report:?}"
        );

        // The cap trip leaves the graph non-quiescent (wave-4 w3, not
        // re-reported); scrub before the leak check.
        let _ = catch_msg(SignalRuntime::flush);
        drop((a, b, c, d, _lvl1, _lvl2, _lvl3));
        let _ = catch_msg(SignalRuntime::flush);
        assert_eq!(
            settled(),
            base,
            "leak: the graph did not return to its baseline cell counts"
        );
    });
}

// =========================================================================
// G3 — the per-window discharge converges across three windows.
// =========================================================================
//
// The core of N5. One window's flush must discharge only its own owed paint,
// every other window's mark must survive, the global gate must keep reporting
// while any mark remains, and the whole thing must converge to a clean gate
// once every owing window has drawn. All four hold.
#[test]
fn g3_a_flush_discharges_only_the_window_it_serves_and_converges() {
    on_main(|| {
        SignalRuntime::flush();

        SignalRuntime::mark_pending_paint_for(WIN_A);
        SignalRuntime::mark_pending_paint_for(WIN_B);
        SignalRuntime::mark_pending_paint_for(WIN_C);
        assert!(
            SignalRuntime::owner_has_pending_paint(WIN_A)
                && SignalRuntime::owner_has_pending_paint(WIN_B)
                && SignalRuntime::owner_has_pending_paint(WIN_C),
            "all three marks must be recorded."
        );

        SignalRuntime::flush_for(WIN_B);
        assert!(
            !SignalRuntime::owner_has_pending_paint(WIN_B),
            "B's own flush must discharge B."
        );
        assert!(
            SignalRuntime::owner_has_pending_paint(WIN_A)
                && SignalRuntime::owner_has_pending_paint(WIN_C),
            "B's flush must NOT discharge A's or C's owed paint (N5)."
        );
        assert!(
            SignalRuntime::has_pending(),
            "the global gate must still report while A and C owe a paint."
        );

        SignalRuntime::flush_for(WIN_A);
        assert!(
            !SignalRuntime::owner_has_pending_paint(WIN_A)
                && SignalRuntime::owner_has_pending_paint(WIN_C),
            "A's flush must discharge A and leave C."
        );
        assert!(
            SignalRuntime::has_pending(),
            "the global gate must still report while C owes a paint."
        );

        SignalRuntime::flush_for(WIN_C);
        assert!(
            !SignalRuntime::owner_has_pending_paint(WIN_C),
            "C's flush must discharge C."
        );
        assert!(
            !SignalRuntime::has_pending(),
            "with every mark discharged the gate must go DOWN — the lockstep \
             restore must not leave a busy-spin behind."
        );
    });
}

// =========================================================================
// G4 — the window-agnostic `flush()` still drains a stranded owner set.
// =========================================================================
//
// The escape hatch `3ec60e179` deliberately kept ("single-window hosts /
// tests rely on it draining the set"). It holds, and it is what makes w3's
// finding specific to `flush_for` rather than a property of the attribution
// set as such.
#[test]
fn g4_the_window_agnostic_flush_still_drains_the_whole_owner_set() {
    on_main(|| {
        SignalRuntime::flush();

        for ghost in 0..8_u64 {
            SignalRuntime::mark_pending_paint_for(0xF00D_0000 + ghost);
        }
        SignalRuntime::mark_pending_paint_broadcast();
        assert!(
            SignalRuntime::has_pending(),
            "the marks must raise the gate."
        );

        SignalRuntime::flush();

        let survivors = (0..8_u64)
            .filter(|g| SignalRuntime::owner_has_pending_paint(0xF00D_0000 + g))
            .count();
        assert_eq!(
            survivors, 0,
            "the window-agnostic `flush()` must still clear the WHOLE owner \
             set (and the broadcast bit) — its documented byte-identical \
             pre-fix behavior."
        );
        assert!(
            !SignalRuntime::has_pending(),
            "and it must leave the wake gate down."
        );
    });
}

// =========================================================================
// G5 — a top-level flush still resets the meter after a nested flush
//      consumed budget.
// =========================================================================
//
// The complement of w1. The accumulation w1 exhibits is bounded by the
// outermost flush: once it returns, the next top-level flush zeroes every
// meter again, so budget consumed by a nested pump is not carried into later
// frames. This is the property that keeps w1 a per-frame defect rather than a
// permanently poisoned graph, and it must not regress.
#[test]
fn g5_a_top_level_flush_resets_the_meter_after_a_nested_flush_consumed_budget() {
    on_main(|| {
        let base = settled();

        let row = Signal::new(0_i32);
        let view = {
            let row = row.clone();
            derived(move || row.get() * 3)
        };
        let trigger = Signal::new(0_i32);
        let _pump = {
            let (trigger, row) = (trigger.clone(), row.clone());
            guarded_effect(move || {
                if trigger.get() == 0 {
                    return;
                }
                // FIVE nested pumps — under the cap of 8, so this flush is
                // clean even with w1's accumulation.
                for i in 1..=5_i32 {
                    row.set(i);
                    SignalRuntime::flush();
                }
            })
        };

        trigger.set(1);
        let pumped = catch_msg(SignalRuntime::flush);
        assert!(
            pumped.is_none(),
            "PRECONDITION BROKEN: five nested pumps are under the cap and must \
             not trip. Got: {pumped:?}"
        );

        // The consumed budget must NOT leak into later frames.
        let mut trips: Vec<(i32, String)> = Vec::new();
        for i in 6..=45_i32 {
            let row = row.clone();
            if let Some(m) = catch_msg(move || {
                row.set(i);
                SignalRuntime::flush();
            }) {
                trips.push((i, m));
            }
        }
        assert!(
            trips.is_empty(),
            "budget consumed by a nested flush must be released when the \
             OUTERMOST flush returns — later top-level frames must each start \
             from a zeroed meter. Trips: {trips:?}"
        );
        assert_eq!(view.get(), 135, "the derived must have tracked to 45 * 3.");

        drop((row, view, trigger, _pump));
        assert_eq!(
            settled(),
            base,
            "leak: the graph did not return to its baseline cell counts"
        );
    });
}

// =========================================================================
// G6 — `forget_owner` scrubs exactly one entry.
// =========================================================================
//
// `forget_owner`'s teardown scrub must drop the named window's mark and nothing
// else, and it must compose with a later `flush_for` so the remaining window
// still converges to a clean gate.
#[test]
fn g6_forget_owner_scrubs_exactly_one_entry() {
    on_main(|| {
        SignalRuntime::flush();

        SignalRuntime::mark_pending_paint_for(WIN_A);
        SignalRuntime::mark_pending_paint_for(WIN_B);

        SignalRuntime::forget_owner(WIN_A);
        assert!(
            !SignalRuntime::owner_has_pending_paint(WIN_A),
            "the scrub must drop the destroyed window's mark."
        );
        assert!(
            SignalRuntime::owner_has_pending_paint(WIN_B),
            "the scrub must NOT touch any other window's mark."
        );

        // A scrub for a window that owes nothing is a documented no-op.
        SignalRuntime::forget_owner(WIN_C);
        assert!(
            SignalRuntime::owner_has_pending_paint(WIN_B),
            "scrubbing an unrelated window must not disturb B."
        );

        SignalRuntime::flush_for(WIN_B);
        assert!(
            !SignalRuntime::owner_has_pending_paint(WIN_B),
            "B's own flush must discharge B after the scrub."
        );
        assert!(
            !SignalRuntime::has_pending(),
            "and the gate must go down — the scrub must not leave a survivor \
             behind to re-raise it."
        );
    });
}
