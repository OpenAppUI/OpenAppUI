//! FIX WITNESS — the runaway-guard family, after the open-ledger card-3 fix
//! (branch `sv2-adversarial`).
//!
//! Three adversarial findings closed together, because they are three holes in
//! ONE mechanism — "what stops a flush that will not converge":
//!
//! * **(a)** `adv_break_v2_wave4_scheduling::w3` +
//!   `adv_break_v2_wave4_release_divergence::w1` — the cap trip `return`ed
//!   from the middle of the derived loop BEFORE the tripping node's
//!   `dirty = false`, so one runaway node abandoned the WHOLE round (every
//!   unrelated effect in the process skipped) AND left `has_pending()` true
//!   forever. The fix QUARANTINES the offender instead: clear its dirty bit,
//!   skip it for the rest of the flush, finish the round.
//! * **(b)** `adv_break_v2_wave4_scheduling::w2` — a pure-derived, effect-free,
//!   fully acyclic graph (a chain plus one summary derived over it) tripped
//!   the cap at 17 links while 16 converged, refuting ARCH §4.3 S4-G2
//!   verbatim. The fix ranks the transitive dirty CLOSURE rather than the
//!   currently-dirty set, so the chain settles in one pass.
//! * **(c) RC-3** — the crate metered RE-RUNS and never metered NEW WORK. A
//!   flush whose every round mints a fresh signal + a fresh computation over
//!   it presents an unbounded supply of nodes whose `iter_count` never leaves
//!   1. The fix adds a per-flush ROUND budget (`FLUSH_ROUND_CAP`), charged by
//!   the settle pass AND the outer loop.
//!
//! # What this file pins that the adversarial witnesses do not
//!
//! The adversarial witnesses are stated as refutations, so they pin the
//! failure's ABSENCE. This file pins the fix's POSITIVE contract, which is
//! what a later regression would quietly take back:
//!
//! * `w1` — the **effect-free** arm of RC-3 (the card's unfiled witness): a
//!   derived-only, cycle-free flush that mints fresh reactive state per
//!   recompute must be stopped by the crate, not by the test's own limit.
//!   `adv_break_v2_wave5_flush_meter::w2` covers the effect-driven arm; the
//!   derived arm reaches a different loop (`settle_deriveds`), which is why
//!   the budget is charged in both.
//! * `w2` — the round-budget diagnostic must be ACTIONABLE: name the budget,
//!   the rounds spent, and the arena growth that identifies the shape.
//! * `w3` — the acyclic depth pin, **well beyond** the 17-link cliff w2 found:
//!   500 links plus a summary, converging with no report and correct values.
//! * `w4` — quarantine LOCALITY: a cap trip in one subgraph must not cost an
//!   unrelated effect its run **in the same round**, and the graph must be
//!   quiescent afterwards with no per-frame re-burn.
//! * `w5` — the public detection channel (`SignalRuntime::last_flush_report`),
//!   including the process-monotonic counter, since in a RELEASE build it is
//!   the only channel there is.
//! * `g1`/`g2` — the two false-trip surfaces the new budget could plausibly
//!   have opened, pinned CLOSED: a genuine cycle must still trip at the
//!   documented per-computation cap with the documented text, and a bounded
//!   mint burst (400 fresh nodes from one body in one flush) must not be a
//!   runaway.
//!
//! # AP#18 revert-replay (performed 2026-07-28)
//!
//! A whole-file revert of `src/` cannot be the replay here, because `w5` names
//! a public type the pre-fix tree does not have (the file would not compile,
//! which is a build error, not a RED witness). The replay is therefore done
//! per fix leg, each a compile-clean revert of exactly one change, with this
//! file unchanged:
//!
//! | reverted | result |
//! |---|---|
//! | `FLUSH_ROUND_CAP = u32::MAX` (budget off) | `w1` + `w2` FAIL, other 5 pass |
//! | rank the dirty SEEDS instead of the closure | `w3` FAILS, other 6 pass |
//! | effect-phase cap trip `return`s instead of quarantining | `w4` FAILS, other 6 pass |
//! | *(fix applied)* | 7 passed |
//!
//! The settle-phase half of the quarantine is replayed by the adversarial
//! witnesses it was written for — `adv_break_v2_wave4_scheduling::w2` / `::w3`
//! and `adv_break_v2_wave4_release_divergence::w1` were RED at the pre-fix tip
//! and are GREEN after. Commands + results are in the landing commit message.
//!
//! **Harness.** Singleton-worker `on_main` (house idiom).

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

use openapp_signals::{derived, guarded_effect, EffectHandle, ReadSignal, Signal, SignalRuntime};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread.
// =========================================================================

use openapp_test_worker::on_main;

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

/// Mirror of the `pub(crate)` `FLUSH_ITER_CAP`. Mirrored rather than imported
/// (the house cap-bump tripwire idiom).
const CAP_MIRROR: u32 = 8;

/// One `(source, derived-over-it)` pair minted by `g2`'s burst.
type MintedPair = (Signal<i32>, ReadSignal<i32>);

// =========================================================================
// The EFFECT-FREE self-replicating walker (RC-3's derived-only arm).
// =========================================================================
//
// Every generation is a fresh source signal plus a fresh `derived` over it;
// the derived's body spawns the NEXT generation and the source is written
// immediately, so the newborn is scheduled into the flush that is already
// running. Not one `effect` is involved and there is no cycle: each newborn
// runs exactly once, so `FLUSH_ITER_CAP` is structurally blind to it — every
// meter in the graph reads 1.
//
// The walker carries its own `BUDGET` so this test TERMINATES even with the
// production budget removed; that is what makes it a measurement of the
// crate's guard rather than a hang.

thread_local! {
    static WALK_BUDGET: Cell<usize> = const { Cell::new(0) };
    static WALK_GENERATIONS: Cell<usize> = const { Cell::new(0) };
    static WALK_NURSERY: RefCell<Vec<ReadSignal<i32>>> = const { RefCell::new(Vec::new()) };
}

fn spawn_derived_generation() {
    let src = Signal::new(0_i32);
    let registration_run = Rc::new(Cell::new(true));
    let d = {
        let s = src.clone();
        let registration_run = Rc::clone(&registration_run);
        derived(move || {
            if registration_run.get() {
                // The registration run happens under the PARENT's tracking
                // frame; read nothing so the parent gains no dependency and
                // the graph stays a forest, not a cycle.
                registration_run.set(false);
                return 0;
            }
            let v = s.get();
            if v == 1 {
                let left = WALK_BUDGET.with(Cell::get);
                if left > 0 {
                    WALK_BUDGET.with(|c| c.set(left - 1));
                    WALK_GENERATIONS.with(|c| c.set(c.get() + 1));
                    spawn_derived_generation();
                }
            }
            v
        })
    };
    src.set(1);
    WALK_NURSERY.with(|n| {
        let mut n = n.borrow_mut();
        n.push(src.read_only());
        n.push(d);
    });
}

/// Run the walker with an artificial `limit`; returns
/// `(generations, panic message, report, has_pending)`.
fn run_derived_walker(limit: usize) -> (usize, Option<String>, openapp_signals::FlushReport, bool) {
    WALK_BUDGET.with(|c| c.set(limit));
    WALK_GENERATIONS.with(|c| c.set(0));
    spawn_derived_generation();
    let msg = catch_msg(SignalRuntime::flush);
    let generations = WALK_GENERATIONS.with(Cell::get);
    let report = SignalRuntime::last_flush_report();
    let pending = SignalRuntime::has_pending();
    WALK_BUDGET.with(|c| c.set(0));
    WALK_NURSERY.with(|n| n.borrow_mut().clear());
    SignalRuntime::drain_graveyard();
    (generations, msg, report, pending)
}

// =========================================================================
// w1 (RC-3, EFFECT-FREE ARM) — a flush whose work is always NEW must be
//     bounded by the crate, not by the caller.
// =========================================================================
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail, CORRECTED by
// its verifier). Exactly ONE assertion here is debug-only: the `msg.is_some()`
// arm, which reads the ARCH §4.3 cap/round-budget PANIC (a `panic!` in debug, a
// bare `log::error!` + return in release, so `catch_msg(flush)` is `None` there
// by construction). It is gated per-ASSERTION.
//
// The first commit of this classification gated the WHOLE test. That left
// `FlushReport::round_budget_exhausted == true` with ZERO release coverage
// anywhere in the corpus — through a PUBLIC, profile-INDEPENDENT API
// (`SignalRuntime::last_flush_report()`, `runtime.rs`, carries no cfg and its
// own rustdoc sells it as the shipped app's telemetry channel). The only
// release-live reader, `w5` below, asserts the NEGATIVE arm only. The
// round-budget bail is a DIFFERENT guard from the per-computation cap that
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design::m2` pins,
// so nothing else covered it. The three arms below other than `msg.is_some()`
// — the flush is STOPPED, the stop is attributed to the round budget, and the
// graph is left quiescent — have no profile dependence and now run in both.
// The RELEASE side of the PANIC's absence is pinned by
// `harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs` and by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[test]
fn w1_an_effect_free_flush_that_mints_state_per_recompute_must_be_bounded() {
    const LIMIT: usize = 300;
    let (generations, msg, report, pending) = on_main(move || run_derived_walker(LIMIT));

    assert!(
        generations < LIMIT,
        "an EFFECT-FREE, CYCLE-FREE flush that mints a fresh signal + a fresh \
         derived on every recompute ran {generations} generations out of the \
         test's own artificial {LIMIT} — i.e. nothing in the crate stopped it \
         and only the test's budget did.\n\
         \n\
         MECHANISM. The only runaway meter used to be \
         `ComputationCell::iter_count`, bumped per re-run of an EXISTING \
         computation. A computation minted DURING a flush starts at 0 (step \
         (1)'s reset has already run), so a body that mints one per recompute \
         presents an unbounded supply of nodes whose meter never leaves 1, and \
         neither `settle_deriveds`' pass loop nor `flush_graph`'s outer loop \
         had a counter of its own.\n\
         \n\
         CONSEQUENCE. The real shape has no artificial limit: a recursive \
         model walker that mints per-node reactive state, a paginator that \
         mints a signal per fetched page. The frame thread hangs inside \
         `flush_graph` with no panic, no `log::error!` and no diagnostic — the \
         window stops painting and stops responding to input. ARCH §4.3's \
         \"runaway guard\" and S4-G3's \"bounded work\" both fail exactly \
         where they are needed most."
    );
    assert!(
        report.round_budget_exhausted,
        "…and the stop must be attributed to the per-flush ROUND budget \
         specifically (the guard that can see new work), not to some \
         incidental limit. Report: {report:?}"
    );
    assert!(
        !pending,
        "…and abandoning the flush must still leave the graph quiescent, or \
         the host's `NextWake` gate busy-spins on work no later flush will \
         drain. has_pending() = {pending}"
    );
    #[cfg(not(debug_assertions))]
    let _ = &msg;
    #[cfg(debug_assertions)]
    assert!(
        msg.is_some(),
        "…and a DEBUG build must fail loudly rather than silently dropping a \
         frame's updates. Got {msg:?}"
    );
}

// =========================================================================
// w2 — the round-budget diagnostic must be ACTIONABLE.
// =========================================================================
//
// The per-computation cycle report can name one offender because its meter is
// per-computation. The round budget's offender is a SHAPE — every round's work
// may be brand new, so no single node is guilty — which is precisely why a
// bare "runaway" string would leave the developer with nowhere to look. The
// report must therefore carry the three facts that identify the shape: the
// budget it blew, the rounds it spent, and the arena GROWTH that says "a body
// is minting reactive state per run".
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). DEBUG-ONLY BY
// DESIGN: the observable below is the ARCH §4.3 cap/round-budget REPORT, which
// is a `panic!` in debug and a bare `log::error!` + return in release. A
// `catch_msg(flush)` therefore yields `Some(report)` in debug and `None` in
// release by construction, and this arm reads that `Some`. The RELEASE side of
// the same contract — the flush TERMINATES, quarantines, and makes no further
// progress — is pinned by
// `harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs` and by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[cfg(debug_assertions)]
#[test]
fn w2_the_round_budget_report_must_name_the_budget_the_rounds_and_the_new_work() {
    const LIMIT: usize = 300;
    let msg = on_main(move || run_derived_walker(LIMIT).1)
        .unwrap_or_else(|| "<no panic — the runaway was not reported at all>".to_string());

    for needle in [
        "openapp-signals",
        "RUNAWAY FLUSH",
        "round budget",
        "COMPUTATION(S) DURING THIS FLUSH",
        "TOP RE-RUN OFFENDERS",
    ] {
        assert!(
            msg.contains(needle),
            "the runaway report must contain {needle:?} — it is the ONLY \
             thing the developer gets, and unlike a cycle it cannot be \
             localised to one node, so the report has to describe the shape. \
             Full message:\n{msg}"
        );
    }
    // Band-aid immunity: the growth figure must be REAL, not a hardcoded 0.
    // The walker mints two cells per generation, so the arena must have grown
    // by more than a handful.
    let grew = msg
        .split("THE GRAPH GREW BY ")
        .nth(1)
        .and_then(|t| t.split(' ').next())
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(0);
    assert!(
        grew > 8,
        "the reported arena growth must be MEASURED, not a placeholder: the \
         walker minted one computation per generation and ran tens of them, \
         so the figure cannot be {grew}. Full message:\n{msg}"
    );
}

// =========================================================================
// w3 — a deep PURE-DERIVED acyclic graph converges, well beyond the cliff.
// =========================================================================
//
// `adv_break_v2_wave4_scheduling::w2` found a hard cliff at 17 links: a chain
// plus ONE summary derived over it tripped the cap, while 16 links converged.
// The mechanism was that the Kahn rank covered only the CURRENTLY-dirty
// deriveds, so the wavefront advanced one link per pass and the summary was
// re-dirtied on every second pass until its `iter_count` blew the cap.
//
// This pins the fix an order of magnitude past the cliff — 500 links, roughly
// 30x — and pins the two things that make it a fix rather than a cap bump:
// the VALUES are right (so the chain really ran), and the whole thing costs a
// SMALL number of rounds (so it collapsed into one topological pass rather
// than merely surviving a bigger budget).
#[test]
fn w3_a_five_hundred_link_pure_derived_chain_with_a_summary_converges() {
    const LINKS: usize = 500;
    let (msg, tip, summary_val, report, pending) = on_main(|| {
        let src = Signal::new(0_i64);
        let mut chain: Vec<ReadSignal<i64>> = Vec::with_capacity(LINKS);
        {
            let s = src.clone();
            chain.push(derived(move || s.get() + 1));
        }
        for i in 1..LINKS {
            let prev = chain[i - 1].clone();
            chain.push(derived(move || prev.get() + 1));
        }
        // The ordinary GUI shape the finding is about: one read-only summary
        // over the whole pipeline (a status line, a validity flag, a total).
        let summary = {
            let c = chain.clone();
            derived(move || c.iter().map(|d| d.get()).sum::<i64>())
        };
        SignalRuntime::flush();
        src.set(1);
        let msg = catch_msg(SignalRuntime::flush);
        let tip = chain[LINKS - 1].peek();
        let summary_val = summary.peek();
        let report = SignalRuntime::last_flush_report();
        let pending = SignalRuntime::has_pending();
        drop((chain, summary, src));
        SignalRuntime::drain_graveyard();
        (msg, tip, summary_val, report, pending)
    });

    assert_eq!(
        msg, None,
        "a PURE-DERIVED, EFFECT-FREE, fully ACYCLIC {LINKS}-link chain plus \
         one summary derived over it must converge. ARCH §4.3 S4-G2: \"a \
         derived-only acyclic graph whose tracked deps are stable as of round \
         start (no effect writes) always converges in one round and can never \
         be reported as a cycle\". Got: {msg:?}"
    );
    assert_eq!(
        tip,
        1 + LINKS as i64,
        "…and the chain must actually have RUN to its tip — a fix that merely \
         stopped reporting would leave a stale value here."
    );
    let expected_summary: i64 = (2..=(LINKS as i64 + 1)).sum();
    assert_eq!(
        summary_val, expected_summary,
        "…and the summary must see every link's converged value."
    );
    assert!(
        !report.is_runaway() && report.rounds <= 4,
        "…in a SMALL number of rounds. The point of the fix is that the rank \
         covers the transitive dirty closure, so the whole chain settles in \
         ONE topological pass; a chain that still advances one link per pass \
         would report ~{LINKS} rounds even if a larger budget let it finish. \
         Report: {report:?}"
    );
    assert!(!pending, "…and the flush must leave the graph quiescent.");
}

// =========================================================================
// w4 — a cap trip is LOCAL: same round, everyone else still runs.
// =========================================================================
//
// `adv_break_v2_wave4_scheduling::w3` pins that an unrelated effect eventually
// observes its write, against a cyclic DERIVED (a trip inside the settle
// phase). This pins the same locality for a trip inside the EFFECT phase,
// which is the other early `return` the fix removed, and it pins it at
// same-ROUND resolution rather than same-flush:
//
// the offending effect is arranged to arm an unrelated observer on its LAST
// legal run, so the observer is dirty in exactly the round the trip happens
// in, and is positioned AFTER the offender in that round's snapshot. Under
// the fix the observer runs; under the pre-fix `return` it does not, and its
// work is deferred to a later frame (or, with the graph left non-quiescent,
// starved indefinitely).
#[test]
fn w4_a_cap_trip_quarantines_locally_and_the_round_still_completes() {
    let (seen_immediately, later_burns, pendings) = on_main(|| {
        // A genuine self-feeding cycle, with NO derived in it — so the ONLY
        // cap-metered node is the effect and the trip is guaranteed to fire
        // in the EFFECT phase (2d), which is the early `return` this arm
        // exists to discriminate. (`adv_break_v2_wave4_scheduling::w3` covers
        // the settle-phase (2c) twin, where the offender is a derived.)
        let a = Signal::new(0_i32);
        // Written by the cyclic effect on its LAST legal run, so the observer
        // below becomes dirty in the very round the trip fires.
        let arm = Signal::new(0_i32);
        let cyc_runs = Rc::new(Cell::new(0_u32));
        let _cyc: EffectHandle = {
            let a = a.clone();
            let arm = arm.clone();
            let cyc_runs = Rc::clone(&cyc_runs);
            guarded_effect(move || {
                let v = a.get();
                cyc_runs.set(cyc_runs.get() + 1);
                if cyc_runs.get() == CAP_MIRROR {
                    arm.set(1);
                }
                a.set(v + 1);
            })
        };

        // The observer. Registered AFTER the offender, so it sits later in
        // the round's dirty-effect snapshot — exactly where the pre-fix
        // `return` cut the round off.
        let seen = Rc::new(Cell::new(-1_i32));
        let _watch = {
            let arm = arm.clone();
            let seen = Rc::clone(&seen);
            guarded_effect(move || seen.set(arm.get()))
        };
        // The registration run of a self-feeding effect already writes, so the
        // very first flush trips. Settle that one out of the way (it is not
        // what this test measures) before arming the frame under test.
        let _ = catch_msg(SignalRuntime::flush);
        let _ = catch_msg(SignalRuntime::flush);

        cyc_runs.set(0);
        seen.set(-1);
        a.set(1);
        let _ = catch_msg(SignalRuntime::flush);
        let seen_immediately = seen.get();

        // Three further frames: the offender must not re-burn, and the gate
        // must stay down.
        let mut later_burns = Vec::new();
        let mut pendings = vec![SignalRuntime::has_pending()];
        for _ in 0..3 {
            let before = cyc_runs.get();
            let _ = catch_msg(SignalRuntime::flush);
            later_burns.push(cyc_runs.get() - before);
            pendings.push(SignalRuntime::has_pending());
        }
        drop((a, arm, _cyc, _watch));
        SignalRuntime::drain_graveyard();
        (seen_immediately, later_burns, pendings)
    });

    assert_eq!(
        seen_immediately, 1,
        "a cap trip must be QUARANTINED, not escalated to abandoning the \
         round: an effect that shares nothing with the offending computation \
         must still run IN THE ROUND THE TRIP HAPPENS IN. It observed \
         {seen_immediately} instead of the 1 the offender wrote on its last \
         legal run. (The pre-fix code `return`ed `CycleHit` from the middle of \
         the loop, which dropped every remaining entry of that round's \
         snapshot — every reactive consumer in the process, however \
         unrelated.)"
    );
    assert!(
        later_burns.iter().all(|b| *b == 0),
        "…and the quarantined offender must not re-burn on later frames. \
         Observed cycle-body runs per subsequent flush: {later_burns:?}. A \
         flat non-zero series is the pre-fix behaviour — every frame reset \
         `iter_count` and replayed the identical trip."
    );
    assert!(
        pendings.iter().all(|p| !*p),
        "…and every one of those flushes must leave the graph quiescent. \
         has_pending() series: {pendings:?}"
    );
}

// =========================================================================
// w5 — the runaway must be detectable by the HOST, in release.
// =========================================================================
//
// In a release build the debug panic is compiled out and what replaces it is a
// `log::error!` — a no-op unless the app installed a `log` sink. `flush()`
// returns `()`. So without a public accessor a shipped app can melt its
// battery on a cyclic subgraph, or silently drop a frame's updates, with
// nothing whatsoever to observe. The monotonic counter is the load-bearing
// field: a host polls at its own cadence, not after every single `flush()`.
#[test]
fn w5_last_flush_report_is_the_hosts_detection_channel() {
    let (healthy, after_cycle, after_second_cycle) = on_main(|| {
        // A converged flush reports nothing.
        let ok = Signal::new(0_i32);
        let d = {
            let ok = ok.clone();
            derived(move || ok.get() + 1)
        };
        ok.set(3);
        SignalRuntime::flush();
        let healthy = SignalRuntime::last_flush_report();
        drop((ok, d));
        SignalRuntime::drain_graveyard();

        let mut reports = Vec::new();
        for _ in 0..2 {
            let a = Signal::new(0_i32);
            let b = {
                let a = a.clone();
                derived(move || a.get() + 1)
            };
            let eff = {
                let a = a.clone();
                let b = b.clone();
                guarded_effect(move || {
                    let next = b.get();
                    a.set(next);
                })
            };
            a.set(1);
            let _ = catch_msg(SignalRuntime::flush);
            reports.push(SignalRuntime::last_flush_report());
            drop((a, b, eff));
            SignalRuntime::drain_graveyard();
        }
        (healthy, reports[0], reports[1])
    });

    assert!(
        !healthy.is_runaway() && healthy.quarantined == 0 && !healthy.round_budget_exhausted,
        "a CONVERGED flush must report no runaway, or the report \
         discriminates nothing. Got {healthy:?}"
    );
    assert!(
        healthy.rounds >= 1,
        "…but it must still report the work it did, so the accessor is \
         plainly live rather than a stub. Got {healthy:?}"
    );
    assert!(
        after_cycle.is_runaway() && after_cycle.quarantined >= 1,
        "a flush that broke a cycle must be detectable through the PUBLIC \
         `SignalRuntime::last_flush_report()`, and must say WHAT happened (a \
         computation was quarantined by the re-run cap). Got {after_cycle:?}"
    );
    assert_eq!(
        after_second_cycle.runaway_flushes,
        after_cycle.runaway_flushes + 1,
        "…and `runaway_flushes` must be PROCESS-MONOTONIC, incrementing once \
         per runaway flush, so a host that samples at its own cadence rather \
         than after every `flush()` cannot miss one. Got {after_cycle:?} then \
         {after_second_cycle:?}"
    );
}

// =========================================================================
// g1 (GREEN PIN) — genuine cycle detection is UNCHANGED.
// =========================================================================
//
// The two false-negative surfaces the fix could have opened. The quarantine
// must not soften the per-computation cap, and the trip must keep the
// documented text and the documented exact-`CAP` pre-trip series (ARCH §4.3:
// "the message text is test-pinned").
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail, CORRECTED by its
// verifier). Only the REPORT-TEXT assertion is debug-only (the cap is a
// `panic!` in debug and a bare `log::error!` + return in release, so
// `catch_msg(flush)` is `None` there by construction); it is gated
// per-ASSERTION. The BOUNDARY assertion — the body runs EXACTLY
// `FLUSH_ITER_CAP` times before the would-be (cap+1)th run trips — counts this
// test's own `seen` series, has no profile dependence, and is the arm that
// makes "the cap fires at the documented boundary" a fact about the shipping
// build and not only the debug one. The RELEASE side of the report is pinned by
// `harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs` and by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[test]
fn g1_a_genuine_cycle_still_trips_at_the_documented_cap_with_the_documented_text() {
    let (series, msg) = on_main(|| {
        let a = Signal::new(0_i32);
        let seen: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let eff = {
            let a = a.clone();
            let seen = Rc::clone(&seen);
            guarded_effect(move || {
                let v = a.get();
                seen.borrow_mut().push(v);
                if v < 100 {
                    a.update(|x| *x += 1);
                }
            })
        };
        seen.borrow_mut().clear();
        let msg = catch_msg(SignalRuntime::flush);
        let series = seen.borrow().clone();
        drop((a, eff));
        SignalRuntime::drain_graveyard();
        (series, msg)
    });

    assert_eq!(
        series.len(),
        CAP_MIRROR as usize,
        "the quarantine must not change WHEN the per-computation cap fires: \
         the body must run EXACTLY FLUSH_ITER_CAP = {CAP_MIRROR} times before \
         the would-be (cap+1)th run trips. Observed {} runs: {series:?}",
        series.len()
    );
    #[cfg(not(debug_assertions))]
    let _ = &msg;
    // DEBUG-ONLY: reads the cap PANIC's text.
    #[cfg(debug_assertions)]
    assert!(
        msg.as_deref().unwrap_or("").contains("cycle detected"),
        "…and the cap trip must keep the pinned \"cycle detected\" text \
         (ARCH §4.3 — the message text is test-pinned). Got {msg:?}"
    );
}

// =========================================================================
// g2 (GREEN PIN) — a BOUNDED mint burst is not a runaway.
// =========================================================================
//
// This is why the new budget counts ROUNDS and not computations-created.
// Building a derived per expanded row, or a whole subtree's reactive state,
// inside one body is an ordinary GUI shape: 400 mints in one body are ONE
// round, not 400. A budget keyed on arena growth would false-trip here, and
// this pin is what forbids that shape of "fix".
#[test]
fn g2_a_bounded_mint_burst_of_four_hundred_nodes_is_not_a_runaway() {
    let (msg, report, minted) = on_main(|| {
        let gate = Signal::new(0_i32);
        let kept: Rc<RefCell<Vec<MintedPair>>> = Rc::new(RefCell::new(Vec::new()));
        let builder = {
            let gate = gate.clone();
            let kept = Rc::clone(&kept);
            guarded_effect(move || {
                if gate.get() == 0 {
                    return;
                }
                for i in 0..400_i32 {
                    let s = Signal::new(i);
                    let d = {
                        let s = s.clone();
                        derived(move || s.get() + 1)
                    };
                    kept.borrow_mut().push((s, d));
                }
            })
        };
        gate.set(1);
        let msg = catch_msg(SignalRuntime::flush);
        let report = SignalRuntime::last_flush_report();
        let minted = kept.borrow().len();
        kept.borrow_mut().clear();
        drop((gate, builder));
        SignalRuntime::drain_graveyard();
        (msg, report, minted)
    });

    assert_eq!(minted, 400, "control: the burst really minted 400 pairs");
    assert_eq!(
        msg, None,
        "a BOUNDED mint burst — 400 fresh signal+derived pairs built from one \
         effect body inside one flush, the ordinary 'tree view builds a \
         derived per expanded row' shape — must NOT be classified as a \
         runaway. Got {msg:?}"
    );
    assert!(
        !report.is_runaway(),
        "…and must not be reported as one either. Report: {report:?}"
    );
}
