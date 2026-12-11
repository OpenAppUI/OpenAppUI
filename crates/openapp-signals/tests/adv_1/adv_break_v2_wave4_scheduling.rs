//! ADVERSARIAL BREAK-IT suite, WAVE 4 — **flush scheduling, Kahn ranking and
//! convergence** (branch `sv2-adversarial`).
//!
//! Waves 1-3 attacked ownership, trait contracts and graph-borrow re-entrancy.
//! Wave 4 attacks `graph.rs::flush_graph` purely *as a scheduler*: what it
//! promises about ORDER, about TERMINATION, and about what survives a round.
//!
//! The four claims under attack, quoted from the crate's own text:
//!
//! 1. `flush_graph` step (2d), graph.rs: *"Once no derived is dirty, run every
//!    dirty **effect** computation exactly once."* — restated as a
//!    test-pinned SPEC invariant by
//!    `tests/spec_reactivity_effect_reads_derived_observes_converged.rs`:
//!    *"an effect that reads a derived … observes the derived's CONVERGED
//!    value on every re-fire — the derived recomputes BEFORE the effect
//!    runs"*.
//! 2. ARCH §4.3 cycle classification, quoted verbatim by
//!    `tests/spec_runaway_acyclic_effect_chain_classified_as_cycle.rs`: the
//!    per-computation cap *"is a runaway guard, not a pure cycle oracle"*, and
//!    it fires *"in exactly two situations — a genuine dynamic cycle, or an
//!    acyclic **effect** cascade more than `FLUSH_ITER_CAP` rounds deep"*.
//! 3. `SignalRuntime::flush` rustdoc, runtime.rs: *"A cycle … panics in debug
//!    with a cycle report; in release the runtime breaks at the iteration cap,
//!    logs an error via the [`log`] facade, and returns."*
//! 4. `run_computation`'s `PopOnDrop` rustdoc, graph.rs: the guard exists so
//!    the bookkeeping a re-run mutates is repaired *"on EVERY exit path,
//!    including a panic-unwind out of `f()`"*.
//!
//! **What wave 4 found.** All four claims break.
//!
//! * `w1` — claim 1 is false whenever TWO effects are dirty in the same round
//!   and the earlier one writes a derived's source: the later one reads the
//!   pre-recompute value. The pinned SPEC witness only ever has one effect, so
//!   it never reaches the case.
//! * `w2` — claim 2 is false: a **pure-derived, effect-free, fully acyclic**
//!   graph — a 17-link computed chain plus one summary derived that reads
//!   every link — trips the cap and hard-panics. Sixteen links converge.
//!   This is a THIRD situation the classification does not admit, and it is an
//!   ordinary GUI shape (a pipeline plus a status line over it).
//! * `w3` — claim 3 understates the blast radius: the cap trip abandons the
//!   WHOLE flush, so a completely unrelated effect never runs, `has_pending()`
//!   stays true forever, and every later flush re-trips. One bad node freezes
//!   the entire process's reactivity.
//! * `w4` — claim 4 is only half kept: `PopOnDrop` restores the tracking stack
//!   on unwind but nothing restores the DEP SET, which `run_computation`
//!   cleared before invoking the closure. A transient panic mid-body leaves
//!   the computation permanently subscribed to a prefix of its deps — a silent
//!   lost update that `has_pending()` reports as "nothing to do".
//! * `w5` — the cycle report names only a `pub(crate)` slotmap key, which no
//!   application developer can map back to source. `w2` makes that report
//!   reachable from correct code, so it is now the FIRST thing such a
//!   developer sees.
//!
//! Six green pins record attacks that FAILED, including the two the brief
//! predicted would succeed and did not: a 1000-deep chain whose topological
//! rank is REVERSED mid-flush converges in two passes well inside the cap
//! (`g1`), and computations minted from inside an effect body during a live
//! flush are ranked and converge in that same flush (`g2`).
//!
//! Deliberately NOT re-reported (known from waves 1-3): the nested-`flush()`
//! defeat of the cycle cap, derived-output writability, scope-teardown
//! staleness, the panic-unsafe *registration* path, and the leak-sentinel /
//! `PENDING_PAINT_OWNERS` gaps.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, EffectHandle, ReadSignal, Signal, SignalRuntime};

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

// #########################################################################
// RED WITNESSES
// #########################################################################

// =========================================================================
// W1 — an effect reads a STALE derived inside one converged flush.
// =========================================================================
//
// `flush_graph`'s round is: (2c) run the dirty deriveds to a fixed point, THEN
// (2d) run the dirty effects. Step (2d) snapshots `dirty_effects` ONCE
// (graph.rs:834-846) and then runs the whole snapshot — but an effect in that
// snapshot may WRITE a signal, which re-dirties a derived that (2c) has
// already finished with. Every effect AFTER the writer in the snapshot then
// reads that derived's pre-recompute value. The derived phase does not
// re-open; it re-opens only on the NEXT round, after the whole snapshot has
// run.
//
// The crate states the opposite as a contract in two places: graph.rs's own
// step (2d) ("Once no derived is dirty, run every dirty effect …") and the
// test-pinned SPEC witness
// `tests/spec_reactivity_effect_reads_derived_observes_converged.rs`, whose
// header asserts "the derived recomputes BEFORE the effect runs". That
// witness stays green only because its graph has exactly ONE effect and the
// source write happens OUTSIDE the flush, so the writer-then-reader ordering
// it would need never occurs.
//
// CONTROL. The identical (source, derived) pair is also watched by a DERIVED
// consumer. Deriveds are Kahn-ranked inside (2c), so the derived consumer
// never once observes a torn pair — same graph, same flush, same source
// values. That is what makes this an ordering defect in the effect phase and
// not a property of the graph.
//
// Consequence. Effects are the framework's side-effect boundary: persistence,
// logging, analytics, IPC, `openapp-net` requests. A torn read there is not a
// transient the next round repairs — the write already left the process. The
// second assertion below pins the permanent form: a perfectly ordinary
// "record the value the first time this fires" latch keeps the stale number
// forever, even though the flush goes on to converge correctly.
#[test]
fn w1_an_effect_must_never_read_a_stale_derived_inside_one_flush() {
    on_main(|| {
        let src = Signal::new(1_i32);
        let tick = Signal::new(0_i32);
        let scaled = {
            let src = src.clone();
            derived(move || src.get() * 10)
        };

        // CONTROL consumer: a DERIVED that watches the same pair.
        let ctrl_log: Rc<RefCell<Vec<(i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));
        let _ctrl = {
            let (src, scaled) = (src.clone(), scaled.clone());
            let log = Rc::clone(&ctrl_log);
            derived(move || {
                let pair = (src.get(), scaled.get());
                log.borrow_mut().push(pair);
                pair
            })
        };

        // The writer effect: reacts to `tick`, writes `src`.
        let _writer = {
            let (tick, src) = (tick.clone(), src.clone());
            guarded_effect(move || {
                let n = tick.get();
                src.set(n + 1);
            })
        };

        // The reader effect: also reacts to `tick`, and reads the pair. It is
        // LATER in the dirty-effect snapshot than the writer.
        let eff_log: Rc<RefCell<Vec<(i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));
        let first_seen = Rc::new(Cell::new(None::<i32>));
        let _reader = {
            let (tick, src, scaled) = (tick.clone(), src.clone(), scaled.clone());
            let log = Rc::clone(&eff_log);
            let first = Rc::clone(&first_seen);
            guarded_effect(move || {
                let t = tick.get();
                let pair = (src.get(), scaled.get());
                log.borrow_mut().push(pair);
                // "Fire once, when the trigger first arrives" — the ordinary
                // latch idiom. Whatever it captures, it keeps.
                if t == 5 && first.get().is_none() {
                    first.set(Some(pair.1));
                }
            })
        };

        SignalRuntime::flush();
        eff_log.borrow_mut().clear();
        ctrl_log.borrow_mut().clear();

        tick.set(5);
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "precondition: the flush must have converged"
        );

        let coherent = |(s, d): &(i32, i32)| *d == *s * 10;
        let ctrl_torn: Vec<(i32, i32)> = ctrl_log
            .borrow()
            .iter()
            .copied()
            .filter(|p| !coherent(p))
            .collect();
        let eff_torn: Vec<(i32, i32)> = eff_log
            .borrow()
            .iter()
            .copied()
            .filter(|p| !coherent(p))
            .collect();

        assert!(
            ctrl_torn.is_empty(),
            "CONTROL BROKEN — the derived consumer saw torn pairs {ctrl_torn:?}; \
             the control is supposed to be glitch-free (Kahn ranking inside \
             flush_graph step (2c)). Observations: {:?}",
            ctrl_log.borrow()
        );

        assert!(
            eff_torn.is_empty(),
            "W1: an EFFECT observed a stale derived inside a single converged \
             flush. It recorded {eff_torn:?} — pairs where `scaled != src * 10` \
             — while the CONTROL derived consumer of the very same (src, \
             scaled) pair, in the same flush, recorded only coherent pairs \
             {ctrl:?}.\n\
             \n\
             MECHANISM: graph.rs:834-846 snapshots the dirty EFFECT set once \
             per round and then runs the whole snapshot (graph.rs:847-861). \
             The writer effect's `src.set(..)` re-dirties `scaled` via \
             `Graph::enqueue_write` (graph.rs:346), but the derived phase \
             (2c, graph.rs:701-831) has already exited for this round, so \
             every effect later in the SAME snapshot reads the pre-recompute \
             value. This directly contradicts graph.rs's own step (2d) \
             (\"Once no derived is dirty, run every dirty effect …\") and the \
             test-pinned invariant in \
             tests/spec_reactivity_effect_reads_derived_observes_converged.rs \
             (\"the derived recomputes BEFORE the effect runs\"); that witness \
             stays green only because its graph has a single effect.\n\
             \n\
             CONSEQUENCE: effects are the framework's side-effect boundary — \
             persistence, logging, analytics, IPC, openapp-net requests. The \
             later round does re-run the effect with the right value, but the \
             wrong-valued side effect has already escaped the process. Here \
             the permanent form is pinned too: the ordinary \"capture it the \
             first time this fires\" latch recorded {first:?} instead of the \
             converged {want}.\n\
             \n\
             FIX: after each effect in the (2d) snapshot returns, re-check for \
             newly-dirty deriveds and re-enter (2c) before running the next \
             effect (i.e. make (2c)/(2d) one interleaved fixed point rather \
             than two phases), or collect the effect snapshot one effect at a \
             time so a writer opens a fresh derived pass for its successors.",
            ctrl = ctrl_log.borrow(),
            first = first_seen.get(),
            want = src.peek() * 10,
        );
    });
}

// =========================================================================
// W2 — a PURE-DERIVED, EFFECT-FREE, ACYCLIC graph trips the cycle cap.
// =========================================================================
//
// The Kahn rank in (2c) is computed over the CURRENTLY-DIRTY derived set only
// (graph.rs:707-789). In a plain computed chain `d1 → d2 → … → dL`, only `d1`
// is dirty when the source is written — `d2` becomes dirty only once `d1` has
// actually run. So the chain cannot be ranked in one pass; it advances exactly
// ONE LINK PER PASS of the inner loop at graph.rs:701.
//
// That alone is harmless: each link runs once, so each link's `iter_count`
// reaches 1. It stops being harmless the moment ANY node reads more than one
// link — a summary/aggregate derived, a "is the pipeline valid" flag, a status
// line. Such a node is re-dirtied as the wavefront passes it and is re-run
// roughly every second pass, so its `iter_count` grows with the chain length
// while every other node's stays at 1. Past `FLUSH_ITER_CAP = 8` the cap fires
// and `SignalRuntime::flush` panics (debug) / abandons the flush (release).
//
// There is no cycle here and there is not a single effect in the graph.
// ARCH §4.3's classification — quoted verbatim by
// `tests/spec_runaway_acyclic_effect_chain_classified_as_cycle.rs` — admits
// exactly two triggers, "a genuine dynamic cycle, or an acyclic EFFECT cascade
// more than FLUSH_ITER_CAP rounds deep". This is neither.
//
// TWO CONTROLS, both in this test:
//   * a 400-link chain with NO summary derived converges fine — so depth by
//     itself is not the problem; and
//   * the SAME construction at 16 links converges — the failure is a hard
//     cliff at 17, i.e. purely a function of how many passes the wavefront
//     takes, not of anything the app did wrong.
fn chain_with_summary_flush(links: usize) -> Option<String> {
    let src = Signal::new(0_i64);
    let mut chain: Vec<ReadSignal<i64>> = Vec::with_capacity(links);
    {
        let s = src.clone();
        chain.push(derived(move || s.get() + 1));
    }
    for i in 1..links {
        let prev = chain[i - 1].clone();
        chain.push(derived(move || prev.get() + 1));
    }
    // One read-only summary over the whole pipeline. Writes nothing.
    let summary = {
        let c = chain.clone();
        derived(move || c.iter().map(|d| d.get()).sum::<i64>())
    };
    SignalRuntime::flush();
    src.set(1);
    let msg = catch_msg(SignalRuntime::flush);
    // Keep every handle alive across the flush, then release together.
    drop((chain, summary, src));
    msg
}

#[test]
fn w2_a_pure_derived_acyclic_graph_must_never_trip_the_cycle_cap() {
    let (control_chain_only, table) = on_main(|| {
        // CONTROL A — a 400-link chain with no summary at all.
        const DEEP: usize = 400;
        let src = Signal::new(0_i64);
        let mut chain: Vec<ReadSignal<i64>> = Vec::with_capacity(DEEP);
        {
            let s = src.clone();
            chain.push(derived(move || s.get() + 1));
        }
        for i in 1..DEEP {
            let prev = chain[i - 1].clone();
            chain.push(derived(move || prev.get() + 1));
        }
        SignalRuntime::flush();
        src.set(5);
        let deep_msg = catch_msg(SignalRuntime::flush);
        let tip_ok = chain[DEEP - 1].peek() == 5 + DEEP as i64;
        drop((chain, src));
        SignalRuntime::drain_graveyard();

        // The scan: identical shape, chain length varied around the cliff.
        let mut rows: Vec<(usize, Option<String>)> = Vec::new();
        for links in [8_usize, 12, 16, 17, 20, 40] {
            rows.push((links, chain_with_summary_flush(links)));
            SignalRuntime::drain_graveyard();
        }
        ((deep_msg, tip_ok), rows)
    });

    let (deep_msg, tip_ok) = control_chain_only;
    assert!(
        deep_msg.is_none() && tip_ok,
        "CONTROL BROKEN — a 400-link chain with NO summary derived should \
         converge in one flush; got panic {deep_msg:?}, tip correct = {tip_ok}"
    );

    let converged: Vec<usize> = table
        .iter()
        .filter(|(_, m)| m.is_none())
        .map(|(l, _)| *l)
        .collect();
    let tripped: Vec<usize> = table
        .iter()
        .filter(|(_, m)| m.is_some())
        .map(|(l, _)| *l)
        .collect();
    let first_msg = table
        .iter()
        .find_map(|(_, m)| m.clone())
        .unwrap_or_else(|| "<none>".to_string());

    assert!(
        tripped.is_empty(),
        "W2: a PURE-DERIVED, EFFECT-FREE, fully ACYCLIC graph tripped the \
         cycle cap. Chain lengths {converged:?} converged; chain lengths \
         {tripped:?} panicked. First report: {first_msg}\n\
         \n\
         The graph is `src → d1 → d2 → … → dL` plus ONE read-only summary \
         derived that sums every link. Nothing writes anything; there is not \
         a single `effect` in the graph; there is no cycle. Control A in this \
         same test builds a 400-link chain WITHOUT the summary and it \
         converges, so depth alone is fine — adding one aggregate reader over \
         a 17-link chain is what kills it, and 16 links still work.\n\
         \n\
         MECHANISM: the Kahn rank at graph.rs:735-789 is built over the \
         CURRENTLY-dirty derived set only (collected at graph.rs:707-719). A \
         chain link is not dirty until its predecessor has actually run, so \
         the dirty wavefront advances one link per pass of the inner loop at \
         graph.rs:701 and cannot be ranked ahead. Each link therefore reaches \
         `iter_count == 1`, but the summary — which reads EVERY link — is \
         re-dirtied as the wavefront sweeps past it and is re-run about once \
         per two passes, so its `iter_count` grows with L. At L = 17 it \
         reaches 9, exceeds `FLUSH_ITER_CAP` (graph.rs:162) at graph.rs:805, \
         and `flush_graph` returns `CycleHit`.\n\
         \n\
         CONSEQUENCE: this is an ordinary GUI shape — a computed pipeline plus \
         a status line / validity flag / total that reads the whole pipeline. \
         In debug the app hard-panics with \"cycle detected\" on correct code. \
         In release (runtime.rs:226-236) the flush is ABANDONED: the summary \
         keeps a stale value, every effect in the process is skipped for that \
         frame (see w3), `has_pending()` stays true, and the error re-logs \
         every frame. ARCH §4.3's classification — quoted verbatim by \
         tests/spec_runaway_acyclic_effect_chain_classified_as_cycle.rs — \
         admits only \"a genuine dynamic cycle, or an acyclic EFFECT cascade \
         more than FLUSH_ITER_CAP rounds deep\". This is a third case, and it \
         needs no effects at all.\n\
         \n\
         FIX: rank over the TRANSITIVE dirty closure rather than the currently \
         dirty set — a dirty producer's derived consumers are reachable \
         through `SignalCell::subscribers` and can be ranked before they are \
         marked dirty, which collapses the whole chain into one pass and \
         leaves every `iter_count` at 1. Failing that, only charge \
         `iter_count` for a re-run that is NOT explained by a producer that \
         first became dirty after the current pass was ranked."
    );
}

// =========================================================================
// W3 — one bad node abandons the WHOLE flush, forever.
// =========================================================================
//
// `flush_graph` reports a cap trip by `return`ing `CycleHit` from the middle
// of the derived loop (graph.rs:806). That return abandons everything the
// round had not yet done — including phase (2d), so NO effect runs at all,
// however unrelated it is to the offending node.
//
// Nothing repairs it later either. The offending node stays dirty, so
// `has_pending()` (runtime.rs:274) stays true, the host schedules another
// frame, `flush()` resets every `iter_count` (graph.rs:654-660) and replays
// the identical trip. The unrelated effect is starved for the life of the
// process while the runtime burns a frame per wake.
//
// CONTROL: the same unrelated effect, the same write, one flush earlier while
// the offending node is disarmed — it lands immediately.
//
// This is the amplifier for w2: w2 shows the trip is reachable from correct,
// cycle-free application code, and w3 shows what a trip costs everyone else.
#[test]
fn w3_a_cycle_in_one_subgraph_must_not_permanently_starve_the_rest_of_the_app() {
    let (control_seen, seen_after_trip, seen_after_retries, pending, retries, report) =
        on_main(|| {
            // A genuine dynamic self-cycle, armed by a flag so the graph is
            // quiet until we want it.
            let armed = Signal::new(false);
            let self_ref: Rc<RefCell<Option<ReadSignal<i32>>>> = Rc::new(RefCell::new(None));
            let cyclic = {
                let armed = armed.clone();
                let me = Rc::clone(&self_ref);
                derived(move || {
                    if !armed.get() {
                        return 0_i32;
                    }
                    let own = me.borrow().clone();
                    match own {
                        Some(o) => o.get() + 1,
                        None => 0,
                    }
                })
            };
            *self_ref.borrow_mut() = Some(cyclic.clone());

            // A completely unrelated subgraph: its own signal, its own effect.
            // Shares nothing with the cycle.
            let unrelated = Signal::new(0_i32);
            let seen = Rc::new(Cell::new(-1_i32));
            let _watch = {
                let unrelated = unrelated.clone();
                let seen = Rc::clone(&seen);
                guarded_effect(move || seen.set(unrelated.get()))
            };
            SignalRuntime::flush();

            // CONTROL: cycle disarmed — the unrelated write lands.
            unrelated.set(7);
            SignalRuntime::flush();
            let control_seen = seen.get();

            // Arm the cycle, and write the unrelated signal in the same frame.
            armed.set(true);
            unrelated.set(11);
            let report = catch_msg(SignalRuntime::flush);
            let after_trip = seen.get();
            let pending = SignalRuntime::has_pending();

            // Three more frames: does anything self-heal?
            let mut retries = 0_u32;
            for _ in 0..3 {
                if catch_msg(SignalRuntime::flush).is_some() {
                    retries += 1;
                }
            }
            let after_retries = seen.get();

            // Break the closure↔handle Rc cycle so the test leaves nothing.
            *self_ref.borrow_mut() = None;
            (
                control_seen,
                after_trip,
                after_retries,
                pending,
                retries,
                report,
            )
        });

    assert_eq!(
        control_seen, 7,
        "CONTROL BROKEN — with the offending node disarmed the unrelated \
         effect must observe the write immediately"
    );
    assert_eq!(
        seen_after_retries, 11,
        "W3: a cap trip in ONE subgraph starved a completely unrelated \
         subgraph, permanently. The unrelated effect observed \
         {seen_after_trip} immediately after the tripping flush and still \
         {seen_after_retries} after three further flushes, though its own \
         signal was set to 11 in the same frame. Control: the identical \
         effect + write, one flush earlier with the offending node disarmed, \
         observed 7 at once. has_pending() = {pending} (so the host keeps \
         being woken), and {retries}/3 of the recovery flushes panicked \
         again. Report: {report:?}\n\
         \n\
         MECHANISM: the cap check `return`s `FlushOutcome::CycleHit` from \
         inside the derived loop (graph.rs:805-807). That return abandons the \
         rest of the round, so phase (2d) — every dirty effect in the process \
         (graph.rs:833-861) — never runs. The offending computation is left \
         dirty (its `dirty = false` at graph.rs:808 is AFTER the return), so \
         `has_pending()` (runtime.rs:274-282) stays true forever, the host \
         schedules another frame, `flush_graph` step (1) resets every \
         `iter_count` (graph.rs:654-660), and the identical trip replays.\n\
         \n\
         CONSEQUENCE: one runaway node anywhere — in a third-party widget, in \
         one panel, or (per w2) in perfectly correct effect-free code — \
         freezes EVERY reactive consumer in the process. Debug crashes; \
         release (runtime.rs:226-236 logs and returns) leaves a silently dead \
         UI that still burns a frame per wake, because nothing ever drains the \
         pending work. `SignalRuntime::flush`'s rustdoc says the runtime \
         \"breaks at the iteration cap, logs an error … and returns\" — it \
         does not say the rest of the graph is dropped with it.\n\
         \n\
         FIX: quarantine instead of abandoning. On a trip, clear the \
         offending node's dirty bit, record it in a per-flush poison set that \
         suppresses further re-runs of THAT node for the rest of the flush, \
         report it once, and let the remaining ranked deriveds and the whole \
         effect phase run to completion. That preserves the diagnostic while \
         keeping the trip local."
    );
}

// =========================================================================
// W4 — a panic mid re-run permanently truncates the dep set.
// =========================================================================
//
// `run_computation` (graph.rs:907) begins by TAKING the computation's `deps`
// and unsubscribing every one of them, then runs the user closure so the reads
// re-record a fresh dep set. If the closure panics half-way, only the deps it
// reached are re-recorded. The computation stays registered, stays reachable,
// and is now subscribed to a PREFIX of its dependencies.
//
// The crate already recognised this exact exit path: the `PopOnDrop` guard was
// added precisely so the tracking stack is repaired "on EVERY exit path,
// including a panic-unwind out of `f()`". The dep set — mutated by the same
// function, at the same time, for the same reason — got no such guard.
//
// CONTROL: the identical effect, before the panic ever happens, re-runs
// correctly for a write to the later dep. The only difference between the
// control arm and the failing arm is one transient panic in between.
//
// Note the `has_pending()` reading in the message: the runtime reports the
// graph as fully settled while the app's state is silently wrong. There is no
// wake left to repair it.
#[test]
fn w4_a_panicking_rerun_must_not_permanently_truncate_a_computations_dep_set() {
    let (control_value, final_value, pending, panic_msg) = on_main(|| {
        let early = Signal::new(0_i32);
        let late = Signal::new(0_i32);
        let explode = Rc::new(Cell::new(false));
        let seen = Rc::new(Cell::new(-1_i32));

        let _bridge = {
            let (early, late) = (early.clone(), late.clone());
            let explode = Rc::clone(&explode);
            let seen = Rc::clone(&seen);
            guarded_effect(move || {
                let _ = early.get();
                if explode.get() {
                    // A transient failure: a poisoned lock, a bad frame from a
                    // socket, an unwrap that is None for one tick.
                    panic!("transient failure");
                }
                seen.set(late.get());
            })
        };
        SignalRuntime::flush();

        // CONTROL: with the dep set whole, `late` alone re-runs the effect.
        late.set(5);
        SignalRuntime::flush();
        let control_value = seen.get();

        // One transient panic, triggered through the FIRST dep.
        explode.set(true);
        early.set(1);
        let panic_msg = catch_msg(SignalRuntime::flush);
        explode.set(false);

        // The transient condition is gone. A later write to `late` must reach
        // the effect again.
        late.set(99);
        SignalRuntime::flush();
        (
            control_value,
            seen.get(),
            SignalRuntime::has_pending(),
            panic_msg,
        )
    });

    assert_eq!(
        control_value, 5,
        "CONTROL BROKEN — before any panic, a write to the later dep must \
         re-run the effect"
    );
    assert_eq!(
        final_value, 99,
        "W4: one transient panic mid-body left the effect permanently deaf to \
         a dependency it used to have. Before the panic, writing `late` \
         re-ran the effect and it observed 5 (control). After a single caught \
         panic ({panic_msg:?}) — with the failing condition removed — writing \
         `late = 99` re-ran nothing: the effect still holds {final_value}, and \
         `has_pending()` reports {pending}, i.e. the runtime believes the \
         graph is fully settled.\n\
         \n\
         MECHANISM: `run_computation` (graph.rs:910-917) TAKES `deps` and \
         unsubscribes every one of them BEFORE invoking the closure, relying \
         on the closure's reads to re-record them. The closure panicked after \
         reading `early` and before reading `late`, so only `early` was \
         re-recorded; the unwind propagates out of `flush_graph` and nothing \
         restores the rest. The computation stays registered and subscribed to \
         a PREFIX of its dependencies. Note the crate already guards this exact \
         exit path for the OTHER piece of state the same function mutates: the \
         `PopOnDrop` RAII guard (graph.rs:932-942) exists so the tracking-stack \
         pop \"fires on EVERY exit path, including a panic-unwind out of \
         `f()`\". The dep set got no equivalent.\n\
         \n\
         CONSEQUENCE: a silent, permanent lost update with no wake left to \
         repair it — the exact failure `has_pending()` is supposed to make \
         impossible. A widget bound through such an effect simply stops \
         responding to one of its inputs, with no panic, no log, and no way \
         for the app to notice. Any transient panic reachable from a reactive \
         body (a poisoned mutex, a malformed frame, a one-tick `unwrap`) \
         permanently amputates part of the graph.\n\
         \n\
         FIX: extend the existing `PopOnDrop` guard (or add a sibling) to \
         repair the dep set on the unwind path — restore the pre-run `deps` \
         and their subscriber edges, and set `dirty = true` so the next flush \
         re-runs the computation and re-records a complete dep set. Keeping \
         the OLD dep set on unwind is strictly safer than keeping the truncated \
         one: at worst it costs one extra idempotent re-run."
    );
}

// =========================================================================
// W5 — the cycle report cannot be acted on.
// =========================================================================
//
// The debug cap report (runtime.rs:218-224) is:
//
//   openapp-signals: cycle detected at computation ComputationKey(18v1);
//   re-run depth 9 exceeded iteration cap 8 (per ARCH §4.3 cycle handling)
//
// `ComputationKey` is `pub(crate)` (graph.rs:31-38) and never appears in any
// public API, so the identifier in the message is unmappable to source by
// construction — it is a slot index that changes with allocation order. The
// application developer is told there is a cycle and given nothing to search
// for.
//
// The data needed is already collected: `derived` and `effect` are both
// `#[track_caller]` (derived.rs:57, effect.rs:102) and the crate ALREADY
// stores `Location::caller()` per registration in the leak sentinel
// (effect.rs:114-115, signal.rs `record_signal_mint`). None of it reaches this
// message.
//
// w2 promotes this from a nuisance to the front line: it makes the report
// reachable from correct, acyclic, effect-free code, so "cycle detected at
// computation ComputationKey(18v1)" is the FIRST and ONLY thing a developer
// with a perfectly good graph sees. Worse, w2 shows the named node is an
// innocent read-only aggregate, not the structure that caused the pass count.
//
// This asserts the minimum that makes the report usable: a source location.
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
fn w5_the_cycle_report_must_name_a_source_location_the_developer_can_act_on() {
    let msg = on_main(|| {
        let armed = Signal::new(false);
        let self_ref: Rc<RefCell<Option<ReadSignal<i32>>>> = Rc::new(RefCell::new(None));
        let cyclic = {
            let armed = armed.clone();
            let me = Rc::clone(&self_ref);
            derived(move || {
                if !armed.get() {
                    return 0_i32;
                }
                let own = me.borrow().clone();
                match own {
                    Some(o) => o.get() + 1,
                    None => 0,
                }
            })
        };
        *self_ref.borrow_mut() = Some(cyclic.clone());
        SignalRuntime::flush();
        armed.set(true);
        let msg = catch_msg(SignalRuntime::flush);
        *self_ref.borrow_mut() = None;
        msg
    });

    let msg = msg.expect("precondition: the armed self-cycle must trip the cap");
    assert!(
        msg.contains("cycle detected"),
        "precondition: expected the pinned cycle report, got: {msg}"
    );
    assert!(
        msg.contains(".rs:"),
        "W5: the cycle report names nothing an application developer can act \
         on. Full text:\n  {msg}\n\
         The only identifier is a `ComputationKey`, which is `pub(crate)` \
         (graph.rs:31-38), never appears in any public API, and is a slotmap \
         slot index that changes with allocation order — so it is unmappable \
         to source by construction. Compare the crate's other diagnostics: \
         `Graph::dropped_signal_panic` (graph.rs:444-507) spends five \
         paragraphs naming the footgun, the fix and the doc to read.\n\
         \n\
         The needed data is already collected and then discarded: `derived` \
         (derived.rs:57) and `effect` (effect.rs:102) are both \
         `#[track_caller]`, and the crate already records \
         `Location::caller()` per registration for the leak sentinel \
         (effect.rs:114-115). `ComputationCell` simply does not carry it.\n\
         \n\
         CONSEQUENCE: w2 in this file shows the report fires on correct, \
         acyclic, EFFECT-FREE code, and that the node it names is an innocent \
         read-only aggregate rather than the structure responsible. So the \
         first thing a developer with a legitimate graph sees is a crash \
         naming an opaque slot that points at the wrong node, with no file, no \
         line, and no signal name.\n\
         \n\
         FIX: store the `#[track_caller]` `Location` on `ComputationCell` at \
         registration (debug builds are enough — the leak sentinel already \
         pays this cost) and interpolate `file:line` into the report. The \
         pinned \"cycle detected\" substring \
         (tests/spec_runaway_acyclic_effect_chain_classified_as_cycle.rs) is \
         unaffected."
    );
}

// #########################################################################
// GREEN PINS — wave-4 scheduling attacks that FAILED. Kept as regressions.
// #########################################################################

// =========================================================================
// G1 — a 1000-deep chain whose TOPOLOGICAL RANK REVERSES mid-flush still
//      converges, in two passes, well inside the cap. (Attack failed.)
// =========================================================================
//
// The sharpest attack on a rank computed from LAST-RUN deps: build a
// 1000-link chain, then flip a selector so every node's producer becomes its
// successor instead of its predecessor. At rank time every recorded dep still
// describes the OLD direction, so pass 1 runs in exactly the wrong order and
// every node reads a stale producer.
//
// It holds. Pass 1 re-records accurate deps for every node it ran, so pass 2
// ranks correctly and converges — `iter_count` never exceeds 2, and the
// values are right for the new direction. That two-pass bound is the real
// reason w2 has to reach for a chain that is only PARTIALLY dirty: a fully
// dirty subgraph, however badly ordered, is ranked in one pass and repaired
// in the next.
#[test]
fn g1_a_1000_deep_chain_whose_rank_reverses_midflush_converges_within_the_cap() {
    on_main(|| {
        const N: usize = 1000;
        let sel = Signal::new(false);
        let src = Signal::new(1_i64);
        let outs: Rc<RefCell<Vec<Option<ReadSignal<i64>>>>> = Rc::new(RefCell::new(vec![None; N]));
        let recomputes = Rc::new(Cell::new(0_u64));
        let mut handles: Vec<Option<ReadSignal<i64>>> = vec![None; N];

        for (i, handle) in handles.iter_mut().enumerate() {
            let outs_c = Rc::clone(&outs);
            let sel_c = sel.clone();
            let src_c = src.clone();
            let runs = Rc::clone(&recomputes);
            let d = derived(move || {
                runs.set(runs.get() + 1);
                // sel == false: read the PREDECESSOR. sel == true: read the
                // SUCCESSOR — the whole chain's direction inverts.
                let neighbour = if !sel_c.get() {
                    if i == 0 {
                        None
                    } else {
                        outs_c.borrow()[i - 1].clone()
                    }
                } else if i + 1 >= N {
                    None
                } else {
                    outs_c.borrow()[i + 1].clone()
                };
                match neighbour {
                    Some(p) => p.get() + 1,
                    None => src_c.get(),
                }
            });
            outs.borrow_mut()[i] = Some(d.clone());
            *handle = Some(d);
        }
        SignalRuntime::flush();
        assert_eq!(
            handles[N - 1].as_ref().unwrap().peek(),
            N as i64,
            "forward config: d_i == 1 + i"
        );

        recomputes.set(0);
        sel.set(true);
        let msg = catch_msg(SignalRuntime::flush);
        assert!(
            msg.is_none(),
            "a mid-flush rank reversal must not trip the cap: {msg:?}"
        );

        // Reverse config: d_i == 1 + (N - 1 - i).
        let head: Vec<i64> = (0..4)
            .map(|i| handles[i].as_ref().unwrap().peek())
            .collect();
        assert_eq!(
            head,
            vec![N as i64, N as i64 - 1, N as i64 - 2, N as i64 - 3],
            "reversed chain converged to the wrong values"
        );
        assert!(
            recomputes.get() <= 2 * N as u64,
            "the reversal must cost at most two passes over the chain; it cost \
             {} recomputes for N = {N}",
            recomputes.get()
        );
        assert!(!SignalRuntime::has_pending(), "reversal left work pending");

        // Break the outs <-> derived Rc cycle.
        outs.borrow_mut().clear();
    });
}

// =========================================================================
// G2 — a derived AND an effect minted from inside an effect body during a
//      LIVE flush are ranked and converge in that same flush, and are
//      accounted for exactly. (Attack failed.)
// =========================================================================
//
// The lost-update shape this hunts: computation created mid-flush, its
// dependency written LATER in the same round by a sibling effect, so the
// newborn is "one round behind" with nothing left to wake it. It does not
// happen — the sibling's `enqueue_write` marks the newborn dirty like any
// other subscriber, and the next round runs it. The counts pin that the
// newborn pair is real graph state (+1 signal cell, +2 computations) and not
// something the flush half-registered.
#[test]
fn g2_computations_created_during_a_flush_converge_in_that_same_flush() {
    on_main(|| {
        let trigger = Signal::new(0_i32);
        let feed = Signal::new(1_i32);
        let child_seen = Rc::new(Cell::new(-1_i32));
        let child_derived: Rc<RefCell<Option<ReadSignal<i32>>>> = Rc::new(RefCell::new(None));
        let child_effect: Rc<RefCell<Option<EffectHandle>>> = Rc::new(RefCell::new(None));

        // Minter effect — created FIRST, so it is earlier in the round's
        // dirty-effect snapshot than the writer below.
        let _minter = {
            let (trigger, feed) = (trigger.clone(), feed.clone());
            let cd = Rc::clone(&child_derived);
            let ce = Rc::clone(&child_effect);
            let cs = Rc::clone(&child_seen);
            guarded_effect(move || {
                if trigger.get() == 1 && cd.borrow().is_none() {
                    let f = feed.clone();
                    *cd.borrow_mut() = Some(derived(move || f.get() * 100));
                    let f2 = feed.clone();
                    let cs = Rc::clone(&cs);
                    *ce.borrow_mut() = Some(guarded_effect(move || cs.set(f2.get())));
                }
            })
        };
        // Writer effect — same round, runs AFTER the minter, writes the dep
        // the newborns just subscribed to.
        let _writer = {
            let (trigger, feed) = (trigger.clone(), feed.clone());
            guarded_effect(move || {
                if trigger.get() == 1 {
                    feed.set(42);
                }
            })
        };
        SignalRuntime::flush();

        let before = settled();
        trigger.set(1);
        SignalRuntime::flush();
        let after = settled();

        assert_eq!(
            child_derived.borrow().as_ref().unwrap().peek(),
            4200,
            "a derived minted mid-flush must converge in that same flush"
        );
        assert_eq!(
            child_seen.get(),
            42,
            "an effect minted mid-flush must re-run for a dep written later in \
             the same flush"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "mid-flush mint left work pending"
        );
        assert_eq!(
            (after.0 - before.0, after.1 - before.1),
            (1, 2),
            "the mid-flush mint must be exactly one signal cell (the derived's \
             output) and two computations (derived + effect); got {before:?} → \
             {after:?}"
        );

        *child_effect.borrow_mut() = None;
        *child_derived.borrow_mut() = None;
        assert_eq!(
            settled(),
            before,
            "the mid-flush-minted pair must be reclaimed once its handles drop"
        );
    });
}

// =========================================================================
// G3 — registration order does not change the converged output.
//      (Attack failed.)
// =========================================================================
//
// Slotmap iteration order is the collect order for the dirty set and the
// tie-break for equal Kahn ranks, so creation order is genuinely visible to
// the scheduler. It does not leak into results: the same diamond registered in
// either order converges to the same values.
#[test]
fn g3_registration_order_does_not_change_the_converged_output() {
    fn build(reverse: bool) -> (i64, i64, i64) {
        let src = Signal::new(3_i64);
        let mk_left = |s: Signal<i64>| derived(move || s.get() * 2);
        let mk_right = |s: Signal<i64>| derived(move || s.get() + 7);
        let (left, right) = if reverse {
            let r = mk_right(src.clone());
            let l = mk_left(src.clone());
            (l, r)
        } else {
            let l = mk_left(src.clone());
            let r = mk_right(src.clone());
            (l, r)
        };
        let join = {
            let (l, r) = (left.clone(), right.clone());
            derived(move || l.get() * 1000 + r.get())
        };
        SignalRuntime::flush();
        src.set(11);
        SignalRuntime::flush();
        (left.peek(), right.peek(), join.peek())
    }
    let (forward, reversed) = on_main(|| (build(false), build(true)));
    assert_eq!(
        forward, reversed,
        "the same diamond converged differently under two registration orders"
    );
    assert_eq!(forward, (22, 18, 22018), "the diamond converged wrong");
}

// =========================================================================
// G4 — has_pending() is honest around a converged flush. (Attack failed.)
// =========================================================================
//
// The two failure modes hunted here are a lost wake (false while work remains)
// and a busy-spin (true with nothing to do). Neither occurs on the ordinary
// write → flush → idle cycle, including the multi-round case where an effect
// write opens a second round. (w3 and w4 show the two states where this DOES
// go wrong — after a cap trip, and after a panicking re-run — so this pin is
// the baseline they are measured against.)
#[test]
fn g4_has_pending_is_false_after_a_converged_flush_and_true_after_a_write() {
    on_main(|| {
        let a = Signal::new(0_i32);
        let b = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));
        // A two-round cascade: the effect on `a` writes `b`, which the effect
        // on `b` consumes in a second round.
        let _hop = {
            let (a, b) = (a.clone(), b.clone());
            guarded_effect(move || b.set(a.get() + 1))
        };
        let _sink = {
            let b = b.clone();
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                let _ = b.get();
                runs.set(runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        assert!(!SignalRuntime::has_pending(), "idle graph reported pending");

        let before = runs.get();
        a.set(9);
        assert!(
            SignalRuntime::has_pending(),
            "a write must register as pending"
        );
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "a converged multi-round flush must leave nothing pending"
        );
        assert_eq!(b.peek(), 10, "the cascade must have converged");
        assert_eq!(
            runs.get(),
            before + 1,
            "the second-round effect must have run"
        );

        // Idempotent: a second flush with no writes changes nothing.
        SignalRuntime::flush();
        assert!(!SignalRuntime::has_pending());
        assert_eq!(runs.get(), before + 1, "a no-op flush re-ran an effect");
    });
}

// =========================================================================
// G5 — a 2000-wide fan plus an aggregate converges in one flush.
//      (Attack failed.)
// =========================================================================
//
// The width twin of w2. Here every leaf is dirty at once, so the Kahn rank
// sees the whole subgraph, gives the aggregate an indegree of 2000 and runs it
// last — one pass, `iter_count == 1` everywhere. Width is not the hazard;
// w2's hazard is a dirty set that can only be discovered one link at a time.
#[test]
fn g5_a_2000_wide_fan_converges_in_one_flush() {
    on_main(|| {
        const W: usize = 2000;
        let src = Signal::new(1_i64);
        let leaves: Vec<ReadSignal<i64>> = (0..W)
            .map(|i| {
                let src = src.clone();
                derived(move || src.get() + i as i64)
            })
            .collect();
        let total = {
            let leaves = leaves.clone();
            derived(move || leaves.iter().map(|l| l.get()).sum::<i64>())
        };
        SignalRuntime::flush();
        assert_eq!(total.peek(), (0..W as i64).map(|i| 1 + i).sum::<i64>());

        src.set(5);
        let msg = catch_msg(SignalRuntime::flush);
        assert!(msg.is_none(), "a 2000-wide fan tripped the cap: {msg:?}");
        assert_eq!(
            total.peek(),
            (0..W as i64).map(|i| 5 + i).sum::<i64>(),
            "the wide fan converged to the wrong total"
        );
        assert!(!SignalRuntime::has_pending());
    });
}

// =========================================================================
// G6 — a cross-link grown mid-flush between two independently-ranked
//      subgraphs converges correctly. (Attack failed.)
// =========================================================================
//
// Two chains that share nothing; in the same flush a node in chain B starts
// reading chain A's tip for the first time WHILE chain A is itself moving. At
// rank time the edge does not exist, so B's node can be ranked before A's tip.
// It still converges: the newly recorded edge re-dirties B's node and the next
// pass ranks it correctly.
#[test]
fn g6_a_cross_link_grown_midflush_between_two_ranked_subgraphs_converges() {
    on_main(|| {
        let link = Signal::new(false);
        let a_src = Signal::new(1_i64);
        let b_src = Signal::new(100_i64);
        let a1 = {
            let a_src = a_src.clone();
            derived(move || a_src.get() + 1)
        };
        let a2 = {
            let a1 = a1.clone();
            derived(move || a1.get() + 1)
        };
        let b1 = {
            let b_src = b_src.clone();
            derived(move || b_src.get() + 1)
        };
        let b2 = {
            let (b1, a2, link) = (b1.clone(), a2.clone(), link.clone());
            derived(move || {
                if link.get() {
                    b1.get() + a2.get()
                } else {
                    b1.get()
                }
            })
        };
        SignalRuntime::flush();
        assert_eq!(b2.peek(), 101, "pre-link baseline");

        // Grow the cross-link AND move chain A in the same flush.
        link.set(true);
        a_src.set(10);
        let msg = catch_msg(SignalRuntime::flush);
        assert!(
            msg.is_none(),
            "the cross-link flush tripped the cap: {msg:?}"
        );
        assert_eq!(a2.peek(), 12, "chain A must have converged");
        assert_eq!(
            b2.peek(),
            113,
            "the cross-linked node must see chain A's CONVERGED tip (b1 = {}, \
             a2 = {})",
            b1.peek(),
            a2.peek()
        );
        assert!(!SignalRuntime::has_pending());
    });
}
