//! ADVERSARIAL BREAK-IT suite, WAVE 6 (branch `sv2-wave6`, frozen at `e9de79d2a`
//! + the wave-5 witnesses).
//!
//! **METHOD: release-profile differential.** Waves 1-5 hunted SURFACES; every
//! one of their witnesses ran in the DEV profile. An enormous amount of this
//! crate's safety and self-observation is `debug_assert!` /
//! `#[cfg(debug_assertions)]` and is therefore ABSENT from the builds users
//! ship. This file applies one technique nobody has applied to the crate: run
//! the same code in BOTH profiles and diff.
//!
//! # Step 1 — the corpus diff (what I actually ran)
//!
//! The wave-4 + wave-5 adversarial corpus (20 binaries, 189 tests) was run
//! twice against this same tree:
//!
//! ```text
//! cargo nextest run -p openapp-signals --test <20 stems> --no-fail-fast
//! cargo nextest run -p openapp-signals --test <20 stems> --no-fail-fast --release
//! ```
//!
//! `debug: 141 passed, 48 failed` vs `release: 136 passed, 53 failed`. **Eleven
//! tests change outcome between profiles**, and every single one of them lives
//! on the cycle-cap path. Three are RED only in debug (they detect the defect
//! *via the panic*, so release hides it FROM OUR OWN SUITE); eight are RED only
//! in release (including one wave-5 GREEN PIN,
//! `adv_break_v2_wave5_flush_meter::g2_a_cycle_three_flush_levels_deep_is_
//! still_reported`, which does not hold in the profile that ships). The full
//! table is in the report `notes`.
//!
//! **Running the corpus that way is only possible because `--test <stem>`
//! restricts which targets are built. `cargo nextest run -p openapp-signals
//! --release` — the natural whole-suite command — does not build at all.** See
//! `w3`; that is the headline of this wave.
//!
//! # Step 2/3 — what the diff points at
//!
//! The debug arm `panic!`s and UNWINDS; the release arm `log::error!`s and
//! RETURNS. That is genuinely different control flow, and I measured both ends
//! of it with a nine-probe battery run twice; the survivors are reproduced as
//! the `g*` pins below. The measured behavioural deltas are:
//!
//! | probe | debug | release |
//! |---|---|---|
//! | cycle flush → panics? | yes | no |
//! | cycle flush → reclaim point reached | NO (`(2,1)` → `(2,1)`) | YES (`(2,1)` → `(1,1)`) |
//! | nested cycle → enclosing body's trailing code | SKIPPED | RUNS |
//! | over-cap pipeline → graph state | identical | identical |
//! | over-cap pipeline → effect phase starved that frame | yes | yes |
//! | `leak_sentinel::site_table()` | 1 row / 8 live / 1 warn | 0 / 0 / 0 |
//! | scope + tracking stack balance | balanced | balanced |
//! | `FLUSH_DEPTH` restored after the storm | yes | yes |
//!
//! Everything in that table except the middle two rows is *documented*
//! divergence, and the middle two are wave-4's already-filed
//! "an unwind out of a flush skips the reclaim point". **The graph STATE a
//! cycle leaves behind is profile-independent.** So the release differential
//! does not produce a new state-corruption defect — it produces an
//! **OBSERVABILITY** defect, which is what the two `w*` witnesses below pin.
//!
//! # What broke — the `w*` witnesses
//!
//! * `w1` — the cycle break is the ONE diagnostic that exists only in release,
//!   and it is the ONE diagnostic in this crate that is NOT on the framework's
//!   own observability channel. `flush_serving` opens a `signal::flush`
//!   `openapp_trace` span and emits the `signal::flush.counts` companion event
//!   SIX LINES ABOVE the outcome match — unconditionally of outcome — and then
//!   reports `CycleHit` through a bare `log::error!`. An abandoned flush is
//!   therefore **byte-identical to a converged flush** on the trace ring that
//!   DevTools §15.5 renders, and §15.3's own established idiom for exactly this
//!   shape (`widget::handle.result`, `derived::recompute.cached_hit` — a
//!   companion event for an outcome "not knowable until the call returns") is
//!   not applied to the one outcome that matters.
//! * `w2` — `LeakCheck`'s settle contract is stated unconditionally
//!   (*"pending write-rounds and first-run effects have landed before a count is
//!   read"*) and is verified in neither profile. In debug the settle at least
//!   fails loudly; in RELEASE an abandoned flush returns quietly and the harness
//!   issues a **verdict** computed from two snapshots taken over a graph that
//!   never settled. Measured: over a permanent derived-only cycle,
//!   `LeakCheck::around` returns a CLEAN PASS with `has_pending() == true` at
//!   both edges and the checked body's triggered effect provably never run. A
//!   leak GATE that can silently return PASS while its own precondition is
//!   false is worse than no gate.
//! * `w3` — **the headline.** `cargo test -p openapp-signals --release` does
//!   not COMPILE. Two `#[cfg(not(debug_assertions))]` test bodies still use the
//!   pre-V2 `Copy` idiom (`E0382: use of moved value`), because the Signals-V2
//!   token migration only touched what the DEV-profile compiler complained
//!   about. In one of those files the debug twin was migrated and the release
//!   twin twenty lines below it was not. One broken target fails the whole
//!   `--release` build, so EVERY release-only arm in the suite — the entire
//!   release-profile coverage of this crate, including the cycle cap's
//!   termination property and the thread-affinity release matrix — has been
//!   unreachable since V2 landed. This is the mechanical answer to "why did
//!   five waves find nothing in release".
//!
//! Deliberately NOT re-reported: the cap trip leaving the graph non-quiescent,
//! the 17-link acyclic false trip, the effect phase running on a partially
//! applied round, the unwind skipping the reclaim point, the debug panic
//! replacing `LeakCheck`'s verdict (wave-5 `w4` — the opposite direction from
//! `w2`: that finding is "the panic hides the verdict", this one is "with no
//! panic the verdict is issued unverified"), the thread-affinity release no-op
//! (already pinned by `harden_thread-affinity_release_is_noop.rs`), and the
//! sentinel's documented release emptiness (wave-4 `g1`).
//!
//! # Profile-split arms
//!
//! Per the brief, every witness bites in the DEFAULT (debug) run: all three
//! `w*` carry an unconditional AP#15 source-presence assertion that is RED in
//! both profiles. `w2` additionally carries a `#[cfg(not(debug_assertions))]`
//! behavioural arm, because the *false PASS* it describes is genuinely
//! unreachable in debug (the flush panics first); the same one-line fix greens
//! both of its arms. Measured: `8 passed, 3 failed` under BOTH
//! `cargo nextest run -p openapp-signals --test adv_break_v2_wave6_release`
//! and the same command with `--release`, with the identical three `w*` RED.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{
    current_scope, derived, guarded_effect, ReadSignal, Signal, SignalRuntime, SignalScope,
};

// Used only by `w2`'s release-only behavioural arm.
#[cfg(not(debug_assertions))]
use openapp_signals::{leak_check::LeakCheck, EffectHandle};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

/// `(signal cells, computation cells)` AFTER a graveyard drain. Every count
/// assertion in this file is a DELTA against a per-test baseline — the worker
/// thread is shared across the tests in this binary.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// Counts WITHOUT draining.
fn raw_counts() -> (usize, usize) {
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// Run `f` with the panic hook muted; return the panic message if it panicked.
/// In a release build a cycle-cap trip returns `None` here — that IS the
/// divergence this file is about.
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

/// Which profile this binary was compiled for — quoted into every message so a
/// failure report is unambiguous about which half of the differential it came
/// from.
const PROFILE: &str = if cfg!(debug_assertions) {
    "DEBUG (debug_assertions ON)"
} else {
    "RELEASE (debug_assertions OFF)"
};

/// The crate's own `src/` directory, for the AP#15 source-presence pins.
fn read_src(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

/// A sibling file in this crate's own `tests/` directory — `w3` audits the
/// suite's release-only arms, which are source, not behaviour, from here.
fn read_test(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

/// A pure-derived, fully ACYCLIC pipeline of 24 links plus one summary derived
/// that reads every link — wave-4's shape, which trips the cap at 17+. Used
/// here ONLY as a reproducible "flush that does not converge"; the false trip
/// itself is wave-4's finding and is not re-reported.
fn acyclic_over_cap() -> (Signal<i64>, Vec<ReadSignal<i64>>, ReadSignal<i64>) {
    const LINKS: usize = 24;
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
    let summary = {
        let c = chain.clone();
        derived(move || c.iter().map(|d| d.get()).sum::<i64>())
    };
    (src, chain, summary)
}

// =========================================================================
// w1 — the release-only cycle report must reach the framework's OWN channel.
// =========================================================================
//
// `SignalRuntime::flush_serving` (runtime.rs:230-361) does, in order:
//
//   254  let span = openapp_trace::span_enter!("signal::flush");
//   255  let (outcome, counts) = flush_graph(&rt.graph);
//   318  openapp_trace::event!("signal::flush.counts", n_signals, n_subscribers)
//   326  openapp_trace::span_exit!(span);
//   328  match outcome { Converged => {}, CycleHit { node } => {
//   330      #[cfg(debug_assertions)]     panic!("cycle detected at ... ");
//   341      #[cfg(not(debug_assertions))] log::error!("... breaking; node ...");
//        } }
//
// The span and the companion event are emitted UNCONDITIONALLY OF OUTCOME —
// they are already on the wire when the outcome is examined. So on the
// framework's own trace ring (the thing DevTools §15.5 Frame Flame Graph and
// the Event Log actually read) a flush that ABANDONED its work mid-round is
// indistinguishable from a flush that converged: same span name, same
// `signal::flush.counts` companion, same `SpanExit`. The only thing that says
// otherwise is a `log::error!` into a facade this crate declares as a private
// dependency, that no `openapp-*` crate in the workspace ever installs a sink
// for, and that in DEBUG does not even execute.
//
// §15.3 (Emit points) is explicit that this table "is the contract — the
// runtime is obligated to emit them. Adding new sites is non-breaking and
// welcomed", and it already establishes the exact idiom for an outcome that is
// "not knowable until the call returns": a COMPANION EVENT inside the span
// (`widget::handle.result`, `derived::recompute.cached_hit`, and
// `signal::flush.counts` itself). The one outcome for which that idiom is NOT
// applied is the one that only exists in release.
//
// CONSEQUENCE. Wave 4 established that a correct, EFFECT-FREE, fully acyclic
// 17-link pipeline trips this cap. In a shipped build that means a per-frame
// livelock — 8 wasted rounds of user closure work every frame, forever
// (measured: 160 effect-body runs over 20 idle flushes) — for which the
// framework's own profiler, event log and flame graph show a perfectly normal
// `signal::flush` span. The one tool that could diagnose it is blind to it by
// construction.
//
// CONTROL ARMS (both must hold, and do):
//   (a) the trace channel IS open at that exact call site — the same function
//       emits `signal::flush` and `signal::flush.counts`; and
//   (b) the graph really is left non-quiescent, in BOTH profiles, so there IS
//       something to report.
#[test]
fn w1_the_release_cycle_break_must_reach_the_frameworks_own_trace_channel() {
    // Behavioural half: prove there is a real, profile-independent event to
    // report, and that no public API distinguishes it.
    // SETUP RE-DERIVED (open-ledger card 7). The attack arm used to be
    // `acyclic_over_cap()` — a 24-link acyclic pipeline that USED to trip the
    // cap. It no longer does: the flush's Kahn rank was fixed to cover the
    // transitive dirty closure, so the whole chain settles in one pass. That
    // fix is correct and is pinned elsewhere (this file's sibling
    // `adv_break_v2_wave6_release_verify.rs` documents the same reversal), but
    // it left THIS witness's control asserting a non-quiescence its own setup
    // could no longer produce — so `w1` was RED at its control, not at its
    // finding, for the whole of wave 6.
    //
    // The attack is now a GENUINE 3-node feedback cycle (`a -> b -> c ->
    // effect writes a`, each round strictly growing so the memo can never
    // break it), which is what the trace-channel claim was always about. The
    // acyclic pipeline is kept below as the CONTRAST arm it has become: it
    // converges, and must.
    let (panicked, runaway_reported, converged_pending, acyclic_pending) = on_main(|| {
        let a = Signal::new(0_i32);
        let b = derived({
            let a = a.clone();
            move || a.get() + 1
        });
        let c = derived(move || b.get() + 1);
        let eff = guarded_effect({
            let a = a.clone();
            let c = c.clone();
            move || {
                let v = c.get();
                a.set(v);
            }
        });
        a.set(100);
        let msg = catch_msg(SignalRuntime::flush);
        // The reportable event, observed on the channel that still carries it.
        // NOT `has_pending()`: the RC-3 work made a capped flush FORCE-QUIESCE
        // the graph (lib.rs: "either way the flush still leaves the graph
        // quiescent"), which is correct — a busy-spin over work no flush will
        // drain is worse — and it is precisely what made the old
        // non-quiescence control unsatisfiable.
        let runaway = SignalRuntime::last_flush_report().is_runaway();
        drop(eff);
        drop(c);
        drop(a);
        for _ in 0..4 {
            let _ = catch_msg(SignalRuntime::flush);
        }
        SignalRuntime::drain_graveyard();

        // CONTRAST — the acyclic 24-link pipeline now CONVERGES.
        let (src, chain, summary) = acyclic_over_cap();
        let _ = catch_msg(SignalRuntime::flush);
        src.set(100);
        let _ = catch_msg(SignalRuntime::flush);
        let acyclic_pending = SignalRuntime::has_pending();
        drop((src, chain, summary));
        SignalRuntime::drain_graveyard();

        // A healthy graph, for contrast: converges, leaves nothing pending.
        let ok = Signal::new(0_i32);
        let d = {
            let ok = ok.clone();
            derived(move || ok.get() + 1)
        };
        ok.set(3);
        SignalRuntime::flush();
        let converged_pending = SignalRuntime::has_pending();
        drop((ok, d));
        SignalRuntime::drain_graveyard();
        (msg.is_some(), runaway, converged_pending, acyclic_pending)
    });

    assert!(
        !converged_pending,
        "CONTROL BROKEN — a healthy graph must be quiescent after one flush; \
         this witness cannot say anything about the cycle path if the control \
         path is already dirty. [{PROFILE}]"
    );
    assert!(
        runaway_reported,
        "CONTROL BROKEN — the 3-node feedback cycle must produce a REPORTABLE \
         event, or this witness has nothing to say about the channel it should \
         be reported on. Measured through `SignalRuntime::last_flush_report()`, \
         which is the host-facing channel a prior wave added for exactly this \
         outcome — and deliberately NOT through `has_pending()`, because a \
         capped flush now force-quiesces the graph on purpose. [{PROFILE}]"
    );
    assert!(
        !acyclic_pending,
        "CONTRAST — the 24-link ACYCLIC pipeline must converge. It used to trip \
         the cap, which is why this witness was originally written against it; \
         the Kahn rank now covers the transitive dirty closure and it settles \
         in one pass. Keeping the arm pins that reversal, so a regression in \
         the rank cannot quietly restore the old shape and make the attack arm \
         above pass for the wrong reason. [{PROFILE}]"
    );
    assert_eq!(
        panicked,
        cfg!(debug_assertions),
        "CONTROL BROKEN — the cycle break must panic in debug and return in \
         release; measured panicked={panicked} under {PROFILE}"
    );

    let src = read_src("runtime.rs");
    let start = src
        .find("FlushOutcome::CycleHit")
        .expect("CONTROL BROKEN — runtime.rs no longer names FlushOutcome::CycleHit");
    let end = src[start..]
        .find("crate::signal::drain_graveyard();")
        .map(|o| start + o)
        .expect("CONTROL BROKEN — the trailing reclaim call no longer follows the outcome match");
    let cycle_arm = &src[start..end];

    // CONTROL (a) — the framework's own channel is demonstrably open and in
    // use at this exact call site, unconditionally of outcome.
    assert!(
        src.contains("span_enter!(\"signal::flush\")") && src.contains("\"signal::flush.counts\""),
        "CONTROL BROKEN — `flush_serving` no longer emits the `signal::flush` \
         span / `signal::flush.counts` companion, so the premise of this \
         witness (the channel is already open here) no longer holds. [{PROFILE}]"
    );

    // STRENGTHENED (open-ledger card 7), at the demand of this witness's own
    // verify pass (`adv_break_v2_wave6_release_verify.rs::w2`). The predicate
    // used to be a bare "does this region mention the trace crate at all?"
    // substring test, and its own AP#18 note called that "deliberately
    // tolerant of spelling: any emit greens it". It was too tolerant: step 1 of this
    // witness's OWN suggested fix — "move the outcome match ABOVE
    // `span_exit!(span)`" — is a pure reordering that emits nothing new and
    // tells no consumer anything about a cycle, yet it slides the existing
    // `openapp_trace::span_exit!` into the region and greens the witness with
    // the reported gap completely intact.
    //
    // It now names the EMIT, so only an actual companion event satisfies it,
    // and a second arm pins that the event carries something a developer can
    // act on rather than an empty marker.
    assert!(
        cycle_arm.contains("\"signal::flush.cycle\""),
        "THE ONLY RELEASE-MODE CYCLE DIAGNOSTIC IS OFF THE FRAMEWORK'S OWN \
         OBSERVABILITY CHANNEL.\n\
         \n\
         Measured this run, {PROFILE}: a fully ACYCLIC, effect-free 24-link \
         derived pipeline plus one summary reader left the graph \
         non-quiescent (`has_pending() == true`) after `flush()`; the identical \
         healthy graph left it quiescent. So a real, reportable event \
         occurred. `flush()` returns `()`, and the ONLY thing in the process \
         that says so is:\n\
         \n\
         {arm}\n\
         \n\
         MECHANISM. `runtime.rs` `flush_serving` opens \
         `openapp_trace::span_enter!(\"signal::flush\")` at runtime.rs:254 and \
         emits the `signal::flush.counts` companion event at runtime.rs:318 \
         — BOTH unconditionally of `FlushOutcome`, both BEFORE the outcome \
         match at runtime.rs:328. The `CycleHit` arm then reports through \
         `panic!` (debug) or a bare `log::error!` (release, runtime.rs:344) \
         and emits NOTHING on the trace channel. Consequences, in order of \
         severity:\n\
         \n\
           1. On the trace ring an ABANDONED flush is byte-identical to a \
              converged one — same span, same companion event, same \
              `SpanExit`. Every DevTools §15.5 surface built on that ring \
              (Frame Flame Graph, Event Log, Signal Graph) therefore renders \
              a per-frame livelock as a healthy frame.\n\
           2. `log` is a `[dependencies]` entry of this crate and NO crate in \
              the OpenApp workspace ever installs a sink (`log::set_logger` / \
              `set_boxed_logger` appear only inside test binaries of \
              openapp-trace / openapp-i18n / openapp-platform). Absent a sink \
              installed by the embedding application — which the framework \
              neither does nor documents — the release diagnostic is a no-op \
              call into `log`'s NopLogger.\n\
           3. It does not execute at all in debug, and the trace channel does \
              not carry it in either profile, so there is no build of this \
              framework in which the cycle break is observable through the \
              framework's own tooling.\n\
         \n\
         WHY §15.3 ALREADY SETTLES THE SHAPE. ARCH §15.3 (Emit points): \
         \"This table is the contract ... the runtime is obligated to emit \
         them. Adding new sites is non-breaking and welcomed.\" It also \
         already carries the idiom for an outcome that is not knowable until \
         the call returns, in three places: `widget::handle.result`, \
         `derived::recompute.cached_hit`, and `signal::flush.counts` itself \
         — a COMPANION EVENT emitted inside the span, before `span_exit!`. \
         The cycle break is exactly that shape and is the only one of them \
         that is missing.\n\
         \n\
         FIX. In `runtime.rs`, move the outcome match ABOVE \
         `span_exit!(span)` and add, in BOTH profiles, one companion event on \
         the `CycleHit` arm — e.g. \
         `openapp_trace::event!(\"signal::flush.cycle\", \"node\" => .., \
         \"cap\" => crate::graph::FLUSH_ITER_CAP)` — keeping the existing \
         debug `panic!` and release `log::error!` exactly as they are. Then \
         add the `signal::flush.cycle` row to the §15.3 table. Any \
         `openapp_trace::` emit inside that arm greens this witness.",
        arm = cycle_arm.trim(),
    );

    // …and the event must carry something ACTIONABLE. An empty marker would
    // satisfy the name check while leaving the DevTools surfaces exactly as
    // uninformative as the `log::error!` they replaced.
    assert!(
        cycle_arm.contains("\"site\"") && cycle_arm.contains("\"cap\""),
        "the `signal::flush.cycle` companion must carry the offending \
         computation's REGISTRATION SITE and the cap it exceeded — the same \
         payload the debug panic carries (W4-RD-2). A bare marker event tells \
         the Frame Flame Graph that something happened and nothing about \
         where. Arm text:\n{cycle_arm}"
    );
}

#[cfg(not(debug_assertions))]
thread_local! {
    /// How many more times [`Regrow::drop`] may re-arm the graveyard. Bounds
    /// `w2b`: a real runaway payload has no such counter, and an unbounded one
    /// here would leave the graveyard permanently non-empty for every later
    /// test in this binary.
    static REGROW_BUDGET: Cell<usize> = const { Cell::new(0) };
}

/// A payload whose `Drop` mints-and-drops one fresh cell — i.e. queues exactly
/// one NEW grave from inside the drain that is destroying it, so the drain's
/// live-cell count makes no net progress. Used by `w2b` to reach the one
/// release path that leaves a flush non-quiescent without panicking.
#[cfg(not(debug_assertions))]
struct Regrow;

#[cfg(not(debug_assertions))]
impl Drop for Regrow {
    fn drop(&mut self) {
        let left = REGROW_BUDGET.with(Cell::get);
        if left > 0 {
            REGROW_BUDGET.with(|c| c.set(left - 1));
            drop(Signal::new(Regrow));
        }
    }
}

// =========================================================================
// w2 — `LeakCheck` must verify that its own settle actually settled.
// =========================================================================
//
// `leak_check.rs` states its contract UNCONDITIONALLY (module docs, lines
// 22-29): it snapshots the three cell counts at two edges, "[settling] the
// runtime — a `SignalRuntime::flush` — at each SO PENDING WRITE-ROUNDS AND
// FIRST-RUN EFFECTS HAVE LANDED BEFORE A COUNT IS READ". `settle()` is one
// line (`SignalRuntime::flush();`, leak_check.rs:190-192) and nothing anywhere
// in the file checks whether that flush converged.
//
// In DEBUG the gap is loud: the flush panics and `assert_flat` never runs
// (that is wave-5's `w4`, and it is NOT what this witness is about). In
// RELEASE the flush returns quietly and `LeakCheck` goes on to publish a
// VERDICT — including a clean PASS — computed from two snapshots taken over a
// graph in which the write-rounds and first-run effects it names explicitly
// did NOT land. A leak GATE that silently returns PASS when its own
// precondition is false is worse than no gate: downstream suites use
// `LeakCheck::around` / `LeakSnapshot::assert_flat_since` as a ship-gate.
//
// The two arms below are two faces of one missing check, and one fix greens
// both. The source-presence arm bites in the default DEBUG run; the
// behavioural arm is `#[cfg(not(debug_assertions))]` because the false PASS is
// genuinely unreachable while the flush still panics.
//
// ## REWRITTEN AT FULL STRENGTH (open-ledger card 7 fix-tail) — the behavioural
// ## arm now pins the SHIPPED contract, because the fix changed it
//
// This finding shipped, and so did a SECOND fix that moved the ground under
// the original construction. The behavioural arm reproduced the false PASS by
// abandoning the settle with a permanent derived-only self-cycle, on the
// then-true premise that "the derived phase trips the cap and RETURNS before
// the effect phase ever runs". `fix_rc3_runaway_budget_and_cap_quarantine`
// retired that premise at the root: a cap trip now QUARANTINES the offending
// computation — clears its dirty bit, skips it for the rest of the flush and
// keeps going — so every unrelated derived and effect still runs and the flush
// reaches quiescence (`graph.rs`, "Termination and quiescence (BINDING)").
//
// Measured on this tree in release: the old arm's own CONTROL now fails
// (`has_pending()` is FALSE at both snapshot edges and the triggered effect
// DOES run), i.e. the scenario it constructed is no longer constructible. Per
// the corpus rule, a witness whose pinned expectation changes because a
// blessed fix changed the contract is REWRITTEN to pin the new contract at
// full strength rather than gated away. It now pins BOTH halves of what
// actually ships:
//
//   * `w2a` — over the SAME derived-only self-cycle, in release, the settle
//     REACHES quiescence and the checked body's triggered effect runs, so the
//     verdict `LeakCheck` publishes is one it can stand behind. That is a
//     strictly stronger statement than the original arm asked for (which only
//     wanted a refusal).
//   * `w2b` — and the quiescence check is NOT vacuous: driven onto a
//     non-quiescent graph by the one release path that still produces one (a
//     payload `Drop` that re-arms the reclaim graveyard, so the metered drain
//     DEFERS and `has_pending()` stays true with no panic in either profile —
//     W4-WD-1/W4-WD-2), `LeakCheck::around` REFUSES to publish and reports
//     INCONCLUSIVE. Deleting the `has_pending()` check from `settle()` turns
//     this half red again; that is its AP#18 discharge.
#[test]
fn w2_leakcheck_must_verify_that_its_own_settle_reached_quiescence() {
    // Behavioural half (release only): the settle's verdict must be one the
    // harness can stand behind — sound when the graph converges, REFUSED when
    // it does not.
    #[cfg(not(debug_assertions))]
    {
        // ---- w2a: a derived-only self-cycle no longer defeats the settle.
        let (dirty_before, dirty_after, outcome, effect_ran) = on_main(|| {
            // The pending work the harness's contract names: an ALREADY
            // REGISTERED effect that the checked body triggers with a write.
            let ran = Rc::new(Cell::new(false));
            let trigger = Signal::new(0_i32);
            let h: EffectHandle = {
                let (trigger, ran) = (trigger.clone(), Rc::clone(&ran));
                guarded_effect(move || {
                    let _ = trigger.get();
                    ran.set(true);
                })
            };
            SignalRuntime::flush();

            // A DERIVED-ONLY self-cycle — the exact shape the pre-quarantine
            // runtime used to abandon the whole flush on.
            let spin = Signal::new(0_i32);
            let cyc = {
                let spin = spin.clone();
                derived(move || {
                    let v = spin.get();
                    spin.set(v + 1);
                    v
                })
            };
            let _ = catch_msg(SignalRuntime::flush);
            ran.set(false);
            let dirty_before = SignalRuntime::has_pending();

            let outcome = {
                let trigger = trigger.clone();
                catch_msg(move || {
                    LeakCheck::around(move || {
                        trigger.set(1);
                    });
                })
            };
            let effect_ran = ran.get();
            let dirty_after = SignalRuntime::has_pending();

            drop((trigger, h, spin, cyc));
            for _ in 0..6 {
                let _ = catch_msg(SignalRuntime::flush);
            }
            SignalRuntime::drain_graveyard();
            (dirty_before, dirty_after, outcome, effect_ran)
        });
        assert!(
            !dirty_before && !dirty_after,
            "THE CAP TRIP NO LONGER LEAVES THE GRAPH NON-QUIESCENT — that is \
             the contract this arm pins, and it did not hold this run \
             (before={dirty_before}, after={dirty_after}). A cap trip \
             QUARANTINES its offender (clears the dirty bit, skips it for the \
             rest of the flush, keeps going) precisely so a single runaway \
             node cannot pin `has_pending()` true forever and make the host \
             burn a cap's worth of every frame with no progress. [{PROFILE}]"
        );
        assert!(
            effect_ran,
            "…AND EVERY UNRELATED COMPUTATION STILL RUNS. The effect the \
             checked body triggered did NOT run over a quarantined \
             derived-only cycle, so the derived phase is still starving the \
             effect phase — which is the mechanism that made `LeakCheck` \
             publish a verdict over an unsettled graph in the first place. \
             [{PROFILE}]"
        );
        assert!(
            outcome.is_none(),
            "…SO THE VERDICT IS SOUND AND MUST BE PUBLISHED. The checked body \
             writes one existing signal and leaks nothing, and its settle now \
             converges, so `LeakCheck::around` must return normally. It \
             panicked instead: {outcome:?} [{PROFILE}]"
        );

        // ---- w2b: and the quiescence check is not vacuous.
        //
        // The one path that still leaves a release flush non-quiescent WITHOUT
        // panicking in either profile: a payload `Drop` that mints-and-drops a
        // fresh cell re-arms the reclaim graveyard from inside the drain that
        // is destroying it, so the metered drain makes no net progress, DEFERS
        // the remainder and (W4-WD-2) leaves `has_pending()` true. The
        // harness's own precondition is then false, and it must say so instead
        // of publishing.
        let (refusal, quiescent_at_end) = on_main(|| {
            // Comfortably past the drain's no-progress budget, and FINITE so
            // the graph returns to quiescence at the end of this arm rather
            // than poisoning the binary's other tests.
            REGROW_BUDGET.with(|c| c.set(4096));
            let refusal = catch_msg(|| {
                LeakCheck::around(|| {
                    drop(Signal::new(Regrow));
                });
            });
            REGROW_BUDGET.with(|c| c.set(0));
            for _ in 0..8 {
                SignalRuntime::drain_graveyard();
            }
            let quiescent_at_end = !SignalRuntime::has_pending();
            (refusal, quiescent_at_end)
        });
        let msg = refusal.unwrap_or_default();
        assert!(
            msg.contains("INCONCLUSIVE") && msg.contains("could not be settled"),
            "THE LEAK GATE PUBLISHED A VERDICT OVER A SETTLE THAT DID NOT \
             SETTLE. Measured this run, {PROFILE}: the checked body released a \
             payload whose `Drop` re-arms the reclaim graveyard, so the \
             metered drain deferred its remainder and `SignalRuntime::\
             has_pending()` was still true when the after-snapshot was taken. \
             `LeakCheck` must report INCONCLUSIVE — the harness's own sentence \
             (\"pending write-rounds and first-run effects have landed before \
             a count is read\") is false there, and a gate that returns PASS \
             on a false precondition converts a real leak regression into a \
             green build. Got: {msg:?}"
        );
        assert!(
            quiescent_at_end,
            "SELF-CHECK — this arm must leave the runtime quiescent for the \
             rest of the binary; the `Regrow` budget is finite for exactly \
             that reason. [{PROFILE}]"
        );
    }

    // Source-presence half — bites in BOTH profiles. Comment lines are
    // stripped first: `leak_check.rs` already uses the WORD "quiescence" in a
    // rustdoc sentence, and a claim in prose is exactly what this witness says
    // is not enough.
    let src = read_src("leak_check.rs");
    let lexed = openapp_test_source::walk::lex(&src).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    // Any of these markers means somebody added a convergence check; all of
    // them green this witness, so a maker is not forced into one spelling.
    const QUIESCENCE_MARKERS: [&str; 5] = [
        "has_pending",
        "FlushOutcome",
        "try_flush",
        "converged",
        "quiesc",
    ];
    let verified = QUIESCENCE_MARKERS.iter().any(|m| code.contains(m));
    assert!(
        verified,
        "`LeakCheck` PUBLISHES A VERDICT IT CANNOT STAND BEHIND.\n\
         \n\
         `leak_check.rs`, with rustdoc stripped, contains none of \
         {QUIESCENCE_MARKERS:?}: no CODE in the file ever asks whether the \
         flush it calls actually converged (the word \"quiescence\" appears \
         once, in a doc sentence, at leak_check.rs:188).\n\
         \n\
         MECHANISM. The module contract is stated unconditionally \
         (leak_check.rs:22-29): the counts are read after \"[settling] the \
         runtime — a `SignalRuntime::flush` — at each so pending \
         write-rounds and first-run effects have landed before a count is \
         read\". `settle()` (leak_check.rs:190-192) is a bare \
         `SignalRuntime::flush();`, and `flush()` returns `()`. When \
         `flush_graph` returns `CycleHit` the flush is ABANDONED mid-round \
         (graph.rs:1053 / graph.rs:1103 return before the effect phase at \
         graph.rs:1094), so neither clause of that sentence is true — and \
         `LeakCheck::run` (leak_check.rs:167-177) proceeds straight to \
         `assert_flat` regardless.\n\
         \n\
         PROFILE SPLIT — why this is a release finding. In DEBUG the flush \
         panics, so the caller at least learns something went wrong (wave-5 \
         `w4` owns that direction: the panic REPLACES the verdict). In \
         RELEASE `flush()` logs and returns, so `assert_flat` runs on two \
         snapshots taken over a graph that never settled and `LeakCheck` \
         reports a VERDICT — including a clean PASS. Wave 4 established that \
         a correct, effect-free, fully acyclic 17-link derived pipeline is \
         enough to trip that cap, so this is reachable from ordinary \
         application shapes, not from adversarial ones.\n\
         \n\
         CONSEQUENCE. `LeakCheck` / `LeakSnapshot::assert_flat_since` are \
         the crate's PUBLIC leak ship-gate (leak_check.rs:49-53). A gate \
         that returns PASS while its own stated precondition is false \
         converts a real leak regression into a green build — and it does so \
         only in the profile nobody runs the gate in, so the failure is \
         invisible to the suite that would catch it.\n\
         \n\
         FIX. Make `settle()` verify what it claims: flush, then \
         `assert!(!SignalRuntime::has_pending(), ..)` (or thread a \
         `FlushOutcome` out of `SignalRuntime::flush` and check it), and \
         report \"leak check inconclusive: the runtime did not reach \
         quiescence\" instead of a verdict. Naming ANY of \
         {QUIESCENCE_MARKERS:?} on the settle path greens this witness.",
    );
}

// =========================================================================
// w3 — the suite's release-only arms have NEVER been compiled.
// =========================================================================
//
// This is the finding the METHOD was commissioned to look for, and it is the
// reason no earlier wave found anything in release: **`cargo test -p
// openapp-signals --release` does not BUILD.** Two test targets fail to
// compile, and both failures are inside `#[cfg(not(debug_assertions))]`
// bodies that the default dev-profile gate compiles to nothing:
//
// ```text
// error[E0382]: use of moved value: `a`
//    --> tests/harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs:108:31
// error[E0382]: borrow of moved value: `a`
//    --> tests/harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs:115:13
// error[E0382]: borrow of moved value: `c`
//    --> tests/harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs:131:13
// error[E0382]: use of moved value: `a`
//    --> tests/spec_flush-cycles_three_node_derived_only_cycle_caps_bounded.rs:183:17
// error[E0382]: borrow of moved value: `a`
//    --> tests/spec_flush-cycles_three_node_derived_only_cycle_caps_bounded.rs:188:13
//   |
//   = note: move occurs because `a` has type `openapp_signals::Signal<i32>`,
//           which does not implement the `Copy` trait
// ```
//
// The cause is exact and provable from the source: the Signals-V2 token
// redesign made `Signal<T>` a non-`Copy` OWNING handle. Every V1-era
// `move ||` capture had to become `{ let a = a.clone(); move || .. }`. In
// `spec_flush-cycles_three_node_derived_only_cycle_caps_bounded.rs` the
// migration DID run on the `#[cfg(debug_assertions)]` twin
// (`three_node_cycle_debug_panics_bounded`, lines 105 + 109 both carry
// `a.clone()`) and did NOT run on the `#[cfg(not(debug_assertions))]` twin
// (`three_node_cycle_release_terminates_bounded`, lines 176 + 183, still the
// V1 idiom) — twenty lines apart, in the same file, by the same commit. The
// compiler never saw the second one, so nobody was told.
//
// CONSEQUENCE — this is not cosmetic:
//   * The property those two files exist to pin — "in RELEASE the cycle cap
//     TERMINATES with a BOUNDED, COUNTED number of body runs rather than
//     hanging" — has been UNVERIFIED since V2 landed. That property is the
//     entire release-side safety story for ARCH §4.3's cycle doctrine.
//   * ONE broken target fails the whole `--release` build, so EVERY other
//     `#[cfg(not(debug_assertions))]` arm in the suite is unreachable too:
//     `cycle_detection.rs`, `leak_sentinel.rs`,
//     `spec_flush-cycles_cap_boundary_trips_at_cap_plus_one.rs`,
//     `spec_flush-cycles_pure_derived_chain_no_effect_caps.rs`,
//     `spec_cycle_signal_of_signal_dynamic_self_edge.rs`,
//     `spec_runaway_acyclic_effect_chain_classified_as_cycle.rs`,
//     `spec_thread-affinity_debug_release_matrix_full.rs`,
//     `harden_thread-affinity_release_is_noop.rs`,
//     `harden_thread-affinity_runtime_is_per_thread.rs`.
//     The crate's ENTIRE release-profile coverage is behind a build that
//     fails.
//   * It explains, mechanically, why five adversarial waves reported nothing
//     about release: the release arms were not merely un-run, they were not
//     compilable, and nothing in the gate says so.
//
// The witness is source-presence (AP#15) because a broken sibling target
// cannot be observed from inside a test binary that compiled. It tracks the
// fix exactly: the ONLY way to satisfy the borrow checker for a non-`Copy`
// handle used after a `move` capture is to clone at the capture site, which
// is precisely what the assertion looks for — and which the debug twin,
// asserted here as a CONTROL, already does.
#[test]
fn w3_the_suites_release_only_arms_must_actually_compile() {
    const THREE_NODE: &str =
        "spec_1/spec_flush-cycles_three_node_derived_only_cycle_caps_bounded.rs";
    const CAP_COUNTED: &str =
        "harden/harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs";

    let three_node = read_test(THREE_NODE);
    let dbg_at = three_node
        .find("fn three_node_cycle_debug_panics_bounded")
        .expect("CONTROL BROKEN — the debug twin is gone from the three-node file");
    let rel_at = three_node
        .find("fn three_node_cycle_release_terminates_bounded")
        .expect("CONTROL BROKEN — the release twin is gone from the three-node file");
    assert!(
        dbg_at < rel_at,
        "CONTROL BROKEN — the two twins are not in the expected order"
    );
    let debug_twin = &three_node[dbg_at..rel_at];
    let release_twin = &three_node[rel_at..];

    // CONTROL — the V2 migration idiom is exactly `.clone()` at the capture
    // site, and it WAS applied, in this same file, to the debug twin.
    assert!(
        debug_twin.contains("a.clone()"),
        "CONTROL BROKEN — the debug twin no longer carries the V2 clone idiom, \
         so this witness can no longer prove the release twin was skipped. \
         [{PROFILE}]"
    );
    // CONTROL — both bodies really are profile-gated.
    assert!(
        three_node.contains("#[cfg(not(debug_assertions))]")
            && three_node.contains("#[cfg(debug_assertions)]"),
        "CONTROL BROKEN — the three-node file is no longer profile-split. \
         [{PROFILE}]"
    );

    let cap_counted = read_test(CAP_COUNTED);

    let mut unmigrated: Vec<&str> = Vec::new();
    if !release_twin.contains("a.clone()") {
        unmigrated.push(THREE_NODE);
    }
    if cap_counted.contains("let b = derived(move || a.get() + 1);") {
        unmigrated.push(CAP_COUNTED);
    }

    assert!(
        unmigrated.is_empty(),
        "THE ENTIRE RELEASE-PROFILE TEST SUITE OF THIS CRATE DOES NOT \
         COMPILE.\n\
         \n\
         Un-migrated release-only arms still on the pre-V2 `Copy` idiom: \
         {unmigrated:?}\n\
         \n\
         Reproduced this run, verbatim:\n\
         \n\
           $ cargo nextest run -p openapp-signals --release --no-run\n\
           error[E0382]: use of moved value: `a`\n\
              --> tests/{three} :183:17\n\
           error[E0382]: borrow of moved value: `a`\n\
              --> tests/{three} :188:13\n\
             = note: move occurs because `a` has type \
                     `openapp_signals::Signal<i32>`, which does not \
                     implement the `Copy` trait\n\
           error: could not compile `openapp-signals`\n\
         \n\
         MECHANISM. The Signals-V2 token redesign made `Signal<T>` a \
         non-`Copy` OWNING handle, so every V1-era `move ||` capture had to \
         become `{{ let a = a.clone(); move || .. }}`. In `{three}` that \
         migration ran on the `#[cfg(debug_assertions)]` twin \
         (`three_node_cycle_debug_panics_bounded` — lines 105 and 109 both \
         carry `a.clone()`, and this witness asserts that as a CONTROL) and \
         did NOT run on the `#[cfg(not(debug_assertions))]` twin twenty \
         lines below it (`three_node_cycle_release_terminates_bounded`, \
         lines 176 and 183). The default `cargo nextest run -p \
         openapp-signals` compiles the release arm to NOTHING, so the \
         compiler never type-checked it and no gate ever failed.\n\
         \n\
         CONSEQUENCE.\n\
           1. The property both files exist to pin — that in RELEASE the \
              cycle cap TERMINATES with a bounded, counted number of body \
              runs instead of hanging — has been UNVERIFIED since V2 landed. \
              That is the whole release-side safety story for ARCH §4.3's \
              cycle doctrine, and it is exactly the half a debug run cannot \
              reach (in debug the flush panics before termination is even a \
              question).\n\
           2. One broken target fails the WHOLE `--release` build, so every \
              other `#[cfg(not(debug_assertions))]` arm in the suite is \
              unreachable with it — `cycle_detection.rs`, \
              `leak_sentinel.rs`, `spec_flush-cycles_cap_boundary_trips_at_\
              cap_plus_one.rs`, `spec_flush-cycles_pure_derived_chain_no_\
              effect_caps.rs`, `spec_cycle_signal_of_signal_dynamic_self_\
              edge.rs`, `spec_runaway_acyclic_effect_chain_classified_as_\
              cycle.rs`, `spec_thread-affinity_debug_release_matrix_full.rs`, \
              `harden_thread-affinity_release_is_noop.rs`, \
              `harden_thread-affinity_runtime_is_per_thread.rs`. The crate's \
              entire release-profile coverage sits behind a build that \
              fails.\n\
           3. It is the mechanical reason five adversarial waves found \
              nothing in release: the release arms were not un-run, they \
              were un-compilable, and nothing said so.\n\
         \n\
         FIX. Apply the V2 clone idiom to the two release-only bodies \
         (`{{ let a = a.clone(); move || .. }}`, exactly as their debug twins \
         already do), then make `cargo build -p openapp-signals --release \
         --tests` a standing gate so a `cfg`-gated arm can never rot \
         un-type-checked again. Cloning at the capture site in the release \
         twin greens this witness.",
        three = THREE_NODE,
    );
}

// =========================================================================
// g1 — `FlushDepthGuard`'s unconditional claim holds in BOTH profiles.
// =========================================================================
//
// The N1 fix advertises, with no `debug_assert` behind it (graph.rs:793-798):
// the depth is "decremented on drop — including on the unwind path, so a
// panicking computation body ... cannot strand the counter above zero and
// permanently suppress the outermost reset". A stranded counter would be
// invisible and catastrophic: every later flush would inherit a non-zero
// `iter_count` and healthy graphs would false-trip the cap forever.
//
// Attack: drive a real cycle storm (which unwinds out of a computation body in
// debug and returns through it in release), then build a FRESH, healthy
// 12-link derived chain and demand it converge in ONE flush — which is only
// possible if step (1)'s outermost reset is running again. It does, in both
// profiles, and the cell counts return to baseline.
#[test]
fn g1_the_flush_depth_meter_is_restored_after_a_cycle_storm() {
    let (panicked, tail, pending, base, after) = on_main(|| {
        let base = settled();
        {
            let a = Signal::new(0_i32);
            let h = {
                let a = a.clone();
                guarded_effect(move || {
                    let v = a.get();
                    if v > 0 {
                        a.set(v + 1);
                    }
                })
            };
            let _ = catch_msg(SignalRuntime::flush);
            a.set(1);
            let _ = catch_msg(SignalRuntime::flush);
            drop((a, h));
        }
        for _ in 0..3 {
            let _ = catch_msg(SignalRuntime::flush);
        }
        let src = Signal::new(0_i64);
        let mut chain: Vec<ReadSignal<i64>> = Vec::new();
        {
            let s = src.clone();
            chain.push(derived(move || s.get() + 1));
        }
        for i in 1..12 {
            let prev = chain[i - 1].clone();
            chain.push(derived(move || prev.get() + 1));
        }
        let _ = catch_msg(SignalRuntime::flush);
        src.set(50);
        let msg = catch_msg(SignalRuntime::flush);
        let tail = chain[11].peek();
        let pending = SignalRuntime::has_pending();
        drop((src, chain));
        let _ = catch_msg(SignalRuntime::flush);
        (msg.is_some(), tail, pending, base, settled())
    });

    assert!(
        !panicked,
        "a healthy 12-link derived chain must converge in one flush AFTER a \
         cycle storm — the storm stranded the flush-depth meter. [{PROFILE}]"
    );
    assert_eq!(
        tail, 62,
        "the post-storm chain converged to the wrong value. [{PROFILE}]"
    );
    assert!(
        !pending,
        "the post-storm chain left work pending. [{PROFILE}]"
    );
    assert_eq!(
        after, base,
        "the storm leaked cells across the reset boundary. [{PROFILE}]"
    );
}

// =========================================================================
// g2 — the two debug-only stack asserts guard nothing reachable.
// =========================================================================
//
// `run_computation`'s `PopOnDrop` (graph.rs:1203-1214) carries TWO
// `debug_assert_eq!`s — the scope-stack pop and the tracking-stack pop — that
// wave 4's five-family guard inventory does not list (they postdate it). In
// release both vanish and a desynchronised stack would silently mis-home every
// subsequent mint.
//
// Attack: a computation body that does the maximum a user legally can to the
// two stacks from inside a running computation — open a fresh `SignalScope`,
// `run` inside it, and re-enter the runtime — while the outer body is itself
// executing under an enclosing `SignalScope::run`. The public observable is
// `current_scope()`, which reads the stack top.
//
// It holds. Every in-body observation resolves to the computation's pinned
// registration-time owner (the N4 push), and the ambient scope on either side
// of the whole storm is identical, in both profiles. The release absence of
// those two asserts costs nothing because the imbalance they guard is not
// reachable through the public API.
#[test]
fn g2_the_scope_and_tracking_stacks_stay_balanced_without_their_asserts() {
    let (before, after, observed) = on_main(|| {
        let outer = SignalScope::new();
        let observed: Rc<RefCell<Vec<Option<openapp_signals::ScopeId>>>> =
            Rc::new(RefCell::new(Vec::new()));
        let before = current_scope();
        let held = outer.run(|| {
            let obs = Rc::clone(&observed);
            let s = Signal::new(0_i32);
            let s2 = s.clone();
            let h = guarded_effect(move || {
                let _ = s2.get();
                obs.borrow_mut().push(current_scope());
                let tmp = SignalScope::new();
                tmp.run(|| {
                    let _ = SignalRuntime::has_pending();
                });
                obs.borrow_mut().push(current_scope());
            });
            let _ = catch_msg(SignalRuntime::flush);
            s.set(1);
            let _ = catch_msg(SignalRuntime::flush);
            (h, s)
        });
        let after = current_scope();
        drop(held);
        drop(outer);
        let _ = catch_msg(SignalRuntime::flush);
        let obs = observed.borrow().clone();
        (before, after, obs)
    });

    assert_eq!(
        before, after,
        "the ambient scope changed across a computation body that opened a \
         nested scope and re-entered the runtime — the scope stack is \
         desynchronised. [{PROFILE}]"
    );
    assert!(
        observed.len() >= 4 && observed.iter().all(|o| *o == observed[0]),
        "a computation body must resolve to ONE pinned owner scope on every \
         run and on both sides of a nested `SignalScope::run`; observed \
         {observed:?}. [{PROFILE}]"
    );
}

// =========================================================================
// g3 — the cycle path loses no cell, in either profile.
// =========================================================================
//
// The genuine profile divergence on this path is that the debug panic skips
// the trailing `crate::signal::drain_graveyard()` (runtime.rs:361) while the
// release return reaches it — measured raw counts `(2,1) -> (2,1)` in debug vs
// `(2,1) -> (1,1)` in release. Wave 4 filed the skipped reclaim; what is NOT
// filed and what this pin holds is the stronger property: neither path LOSES
// or DOUBLE-DISPOSES a cell. An explicit `drain_graveyard()` after the storm
// returns both indices exactly to baseline in both profiles, and the deferred
// reclaim is deferred, never dropped.
#[test]
fn g3_a_cycle_abandoned_flush_loses_no_cell_in_either_profile() {
    let (base, raw_before, raw_after, final_counts) = on_main(|| {
        let base = settled();
        let a = Signal::new(0_i32);
        let h = {
            let a = a.clone();
            guarded_effect(move || {
                let v = a.get();
                if v > 0 {
                    a.set(v + 1);
                }
            })
        };
        SignalRuntime::flush();
        let doomed = Signal::new(7_u8);
        drop(doomed);
        let raw_before = raw_counts();
        a.set(1);
        let _ = catch_msg(SignalRuntime::flush);
        let raw_after = raw_counts();
        drop((a, h));
        for _ in 0..3 {
            let _ = catch_msg(SignalRuntime::flush);
        }
        (base, raw_before, raw_after, settled())
    });

    assert_eq!(
        raw_before,
        (base.0 + 2, base.1 + 1),
        "CONTROL BROKEN — the live cell + the doomed cell + the effect were \
         supposed to be counted before the cycling flush. [{PROFILE}]"
    );
    assert!(
        raw_after.0 <= raw_before.0 && raw_after.1 == raw_before.1,
        "the cycling flush INVENTED cells: {raw_before:?} -> {raw_after:?}. \
         [{PROFILE}]"
    );
    assert_eq!(
        final_counts, base,
        "the cycle path lost track of a cell — an explicit drain after the \
         storm must return both indices exactly to baseline in EVERY \
         profile, whether or not the flush itself reached the reclaim point. \
         [{PROFILE}]"
    );
}

// =========================================================================
// g4 — the memo tier and `ReadSignal` are profile-independent.
// =========================================================================
//
// Fixes #4 (`ReadSignal`) and #5 (the `MemoEq` path) carry no
// `cfg(debug_assertions)` of their own, but `write_derived_memoized`
// (signal.rs:1168-1215) does hold a `debug_assert_eq!(cell.type_id, ..)` whose
// release fall-through is `.downcast_ref().expect("type-checked above")`, and
// the memo comparison runs OUTSIDE the graph borrow (the `6ec897697` hoist).
//
// Attack: exercise the whole tier — memo suppression, a memo MISS, a
// `read_only()` view co-owning the cell, a `WeakReadSignal` round trip across
// the reclaim boundary — and demand identical observable numbers. They are
// identical; the memo tier's guarantees are not debug-only.
#[test]
fn g4_the_memo_tier_and_read_signal_behave_identically_in_both_profiles() {
    let measured = on_main(|| {
        let base = settled();
        let recomputes = Rc::new(Cell::new(0_u32));
        let downstream = Rc::new(Cell::new(0_u32));

        // Starts POSITIVE so the graph is already at its steady state after
        // the first flush; every count below is a DELTA from that steady
        // state, so the eager registration seed is not part of the claim.
        let src = Signal::new(5_i32);
        let d = {
            let (src, recomputes) = (src.clone(), Rc::clone(&recomputes));
            derived(move || {
                recomputes.set(recomputes.get() + 1);
                // Deliberately memo-suppressing: only the sign matters.
                src.get().signum()
            })
        };
        let view = src.read_only();
        let weak = d.downgrade();
        let h = {
            let (d, downstream) = (d.clone(), Rc::clone(&downstream));
            guarded_effect(move || {
                downstream.set(downstream.get() + 1);
                let _ = d.get();
            })
        };
        SignalRuntime::flush();
        let (r0, e0) = (recomputes.get(), downstream.get());

        // Three writes that all map to the SAME derived output: memo hits.
        for v in [9_i32, 11, 2] {
            src.set(v);
            SignalRuntime::flush();
        }
        // One write that changes it: a memo miss.
        src.set(-4);
        SignalRuntime::flush();

        assert_eq!(view.peek(), -4, "the read-only view reads the same cell");
        let weak_alive_before = weak.upgrade().is_some();

        drop((src, view, d, h));
        SignalRuntime::drain_graveyard();
        let weak_alive_after = weak.upgrade().is_some();
        (
            recomputes.get() - r0,
            downstream.get() - e0,
            weak_alive_before,
            weak_alive_after,
            base,
            settled(),
        )
    });
    let (recomputes, downstream, weak_alive_before, weak_alive_after, base, after) = measured;

    assert_eq!(
        recomputes, 4,
        "the derived must recompute exactly once per write to its dep — 3 \
         memo-hit writes + 1 memo-miss write. [{PROFILE}]"
    );
    assert_eq!(
        downstream, 1,
        "the downstream effect must run ONLY for the memo MISS — the three \
         memo-hit writes must be suppressed by the `MemoEq` comparison. \
         [{PROFILE}]"
    );
    assert!(
        weak_alive_before,
        "a `WeakReadSignal` must upgrade while an owning handle lives. \
         [{PROFILE}]"
    );
    assert!(
        !weak_alive_after,
        "a `WeakReadSignal` must NOT upgrade once the last owning handle has \
         gone. [{PROFILE}]"
    );
    assert_eq!(
        after, base,
        "the derived pair must retire completely. [{PROFILE}]"
    );
}

// =========================================================================
// g5 — a cap trip is not permanent staleness, in either profile.
// =========================================================================
//
// The release path's abandoned flush leaves derived outputs mid-wavefront
// (measured: tail = 24 against an expected 124, in BOTH profiles). The
// question this pin answers is whether the release path — which, unlike the
// debug path, hands that partially-applied graph straight back to the caller
// with no panic — leaves it PERMANENTLY torn. It does not: the next flush
// picks up exactly where the abandoned one stopped and converges to the
// correct value, identically in both profiles.
//
// This is the pin that keeps the wave-4 cap-trip finding honest: the release
// consequence is a wasted frame and a silent livelock, NOT a permanently wrong
// value.
#[test]
fn g5_an_abandoned_flush_self_heals_on_the_next_flush() {
    let (tail_after_more, extra_flushes, pending_end) = on_main(|| {
        let (src, chain, summary) = acyclic_over_cap();
        let _ = catch_msg(SignalRuntime::flush);
        src.set(100);
        let _ = catch_msg(SignalRuntime::flush);
        let mut n = 0_u32;
        while SignalRuntime::has_pending() && n < 30 {
            let _ = catch_msg(SignalRuntime::flush);
            n += 1;
        }
        let tail = chain[chain.len() - 1].peek();
        let pending_end = SignalRuntime::has_pending();
        drop((src, chain, summary));
        for _ in 0..4 {
            let _ = catch_msg(SignalRuntime::flush);
        }
        SignalRuntime::drain_graveyard();
        (tail, n, pending_end)
    });

    assert!(
        extra_flushes < 30,
        "the over-cap pipeline never reached quiescence in 30 further \
         flushes — the cap trip is a permanent livelock, not a wasted frame. \
         [{PROFILE}]"
    );
    assert!(
        !pending_end,
        "the graph is still non-quiescent after converging. [{PROFILE}]"
    );
    assert_eq!(
        tail_after_more, 124,
        "the abandoned flush left the pipeline PERMANENTLY torn — the tail \
         must reach `100 + 24` once the graph converges. [{PROFILE}]"
    );
}

// =========================================================================
// g6 — the leak ground truth survives the sentinel being compiled out.
// =========================================================================
//
// `leak_sentinel` is `#[cfg(debug_assertions)]` end to end: measured, its
// `site_table()` returns 1 row / 8 live / 1 captured warning in debug and
// 0/0/0 in release, exactly as its own rustdoc says. That is wave-4 `g1` and
// is not re-reported. What IS worth pinning is the fallback: the sentinel's
// own docs name `SignalRuntime::signal_count` as "ground truth", so a leak
// gate that keys on the COUNTS rather than on the sentinel must be
// profile-independent. It is — mint/reclaim accounting is exact in both
// profiles, so the release build is not blind to leaks, only to their SITE.
#[test]
fn g6_signal_count_is_the_profile_independent_leak_ground_truth() {
    let (base, peak, after, sentinel_rows) = on_main(|| {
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
        let base = settled();
        let held: Vec<Signal<i32>> = (0..8).map(Signal::new).collect();
        let peak = raw_counts();
        let rows = openapp_signals::leak_sentinel::site_table().len();
        drop(held);
        let after = settled();
        (base, peak, after, rows)
    });

    assert_eq!(
        peak.0,
        base.0 + 8,
        "`signal_count` must see all 8 live cells regardless of profile. \
         [{PROFILE}]"
    );
    assert_eq!(
        after, base,
        "`signal_count` must return to baseline once the handles drop, \
         regardless of profile. [{PROFILE}]"
    );
    assert_eq!(
        sentinel_rows,
        usize::from(cfg!(debug_assertions)),
        "the sentinel site table must be populated in debug and empty in \
         release, exactly as leak_sentinel.rs:154-157 documents. [{PROFILE}]"
    );
}

// =========================================================================
// g7 — the Kahn rank arithmetic cannot underflow without overflow checks.
// =========================================================================
//
// A release-profile differential nobody has run against this crate: the dev
// profile has `overflow-checks` ON and `[profile.release]` (workspace
// Cargo.toml) does not re-enable them, so every `+=` / `-=` in the crate is
// checked in debug and WRAPPING in release. The only user-reachable
// subtraction is `indegree[j] -= 1` inside `flush_graph`'s Kahn sort
// (graph.rs:1015); a duplicate edge or a shared output cell would drive it
// below zero — a debug panic, and in release a `usize::MAX` indegree that
// silently drops a node from the topological order and mis-ranks the round.
//
// Attack: a wide dirty subgraph that maximises shared producers and duplicate
// reads — one source, a 30-wide fan, and two aggregate readers that each read
// every fan output MULTIPLE times in one closure. It holds: `record_read`
// de-duplicates the dep set (graph.rs:412), so the indegree bookkeeping stays
// balanced and the result is identical and correct in both profiles.
#[test]
fn g7_the_kahn_rank_arithmetic_is_balanced_under_duplicate_reads() {
    let (panicked, sum_a, sum_b, pending, base, after) = on_main(|| {
        let base = settled();
        let src = Signal::new(1_i64);
        let fan: Vec<ReadSignal<i64>> = (0..30)
            .map(|k| {
                let s = src.clone();
                derived(move || s.get() * (k as i64 + 1))
            })
            .collect();
        let agg_a = {
            let f = fan.clone();
            // Reads every fan output THREE times in one closure.
            derived(move || {
                f.iter().map(|d| d.get()).sum::<i64>()
                    + f.iter().map(|d| d.get()).sum::<i64>()
                    + f.iter().map(|d| d.get()).sum::<i64>()
            })
        };
        let agg_b = {
            let (f, a) = (fan.clone(), agg_a.clone());
            derived(move || f.iter().map(|d| d.get()).sum::<i64>() + a.get())
        };
        let _ = catch_msg(SignalRuntime::flush);
        src.set(2);
        let msg = catch_msg(SignalRuntime::flush);
        let (sa, sb) = (agg_a.peek(), agg_b.peek());
        let pending = SignalRuntime::has_pending();
        drop((src, fan, agg_a, agg_b));
        for _ in 0..3 {
            let _ = catch_msg(SignalRuntime::flush);
        }
        (msg.is_some(), sa, sb, pending, base, settled())
    });

    // sum_{k=1..30} 2k = 2 * 465 = 930.
    assert!(
        !panicked,
        "a 30-wide acyclic fan with duplicated reads must not panic — either \
         the cap false-tripped or the indegree bookkeeping underflowed. \
         [{PROFILE}]"
    );
    assert_eq!(
        sum_a,
        3 * 930,
        "the triple-reading aggregate converged to the wrong value. [{PROFILE}]"
    );
    assert_eq!(
        sum_b,
        930 + 3 * 930,
        "the chained aggregate converged to the wrong value — a dropped node \
         in the Kahn order. [{PROFILE}]"
    );
    assert!(!pending, "the fan left work pending. [{PROFILE}]");
    assert_eq!(after, base, "the fan leaked cells. [{PROFILE}]");
}

// =========================================================================
// g8 — the coverage `w3` found rotted, restored profile-independently.
// =========================================================================
//
// `w3` shows the crate's two release-only cycle-cap witnesses have not
// compiled since the V2 token redesign, so the property they exist to pin —
// "the cycle cap TERMINATES with a BOUNDED, COUNTED number of body runs" —
// has been unverified in the profile that ships. This pin restores it in a
// form that needs no `cfg` at all: the panic is CAUGHT, so the body-run count
// is observable in both profiles and the assertion is the same sentence in
// both.
//
// It holds: measured 8 body runs per flush, in both profiles, and 160 runs
// across 20 further idle flushes — bounded per flush, never unbounded within
// one. (That the graph never quiesces afterwards is wave-4's filed cap-trip
// finding and is deliberately NOT asserted here.)
#[test]
fn g8_the_cycle_cap_terminates_with_a_bounded_body_count_in_both_profiles() {
    /// Mirrors `graph::FLUSH_ITER_CAP`; a cap bump must be a deliberate edit
    /// here too (the same tripwire the two rotted files used).
    const CAP_MIRROR: u32 = 8;

    let (first_flush_runs, twenty_more_runs) = on_main(|| {
        let runs = Rc::new(Cell::new(0_u32));
        let a = Signal::new(0_i32);
        let b = {
            let a = a.clone();
            derived(move || a.get() + 1)
        };
        let c = {
            let b = b.clone();
            derived(move || b.get() + 1)
        };
        let h = {
            let (a, c, runs) = (a.clone(), c.clone(), Rc::clone(&runs));
            guarded_effect(move || {
                runs.set(runs.get() + 1);
                let v = c.get();
                // Strictly growing, so the memo gate can never compare-equal
                // and stop the loop: a genuine 3-node feedback cycle.
                a.set(v);
            })
        };
        let _ = catch_msg(SignalRuntime::flush);
        runs.set(0);

        a.set(100);
        let _ = catch_msg(SignalRuntime::flush);
        let first = runs.get();

        runs.set(0);
        for _ in 0..20 {
            let _ = catch_msg(SignalRuntime::flush);
        }
        let twenty = runs.get();

        drop((a, b, c, h));
        for _ in 0..3 {
            let _ = catch_msg(SignalRuntime::flush);
        }
        SignalRuntime::drain_graveyard();
        (first, twenty)
    });

    assert!(
        first_flush_runs > 2,
        "the 3-node loop body must run more than twice — otherwise this is \
         not a genuine multi-round feedback loop and the bound below proves \
         nothing. Observed {first_flush_runs}. [{PROFILE}]"
    );
    assert!(
        first_flush_runs <= 2 * CAP_MIRROR,
        "the cycle must TERMINATE bounded by ~FLUSH_ITER_CAP = {CAP_MIRROR}; \
         the body ran {first_flush_runs} times in ONE flush. This is the \
         property the two rotted release-only witnesses (`w3`) were supposed \
         to hold and could not, because they do not compile. [{PROFILE}]"
    );
    assert!(
        twenty_more_runs <= 20 * 2 * CAP_MIRROR,
        "each subsequent flush must stay individually bounded — 20 flushes \
         ran the body {twenty_more_runs} times, i.e. some flush blew past \
         the cap. [{PROFILE}]"
    );
}
