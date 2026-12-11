//! ════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — DO NOT "FIX", DELETE, OR `#[ignore]` THIS TEST.
//! ════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase4.14 P4.14.2.**
//!
//! This is a falsifiable, executable acceptance gate for the §4.3 S4-G2
//! flush guarantee (`docs/ARCHITECTURE.md` §4.3:1649 — "each derived
//! recomputes at most once per round, regardless of graph depth, creation
//! order, or slot reuse"). The shipped flush VIOLATES S4-G2; this witness
//! pins the violation in executable form and flips GREEN only when the
//! P4.14.2 Kahn-ordered write-round lands.
//!
//! **The gap (RED reason).** `flush_graph` (graph.rs:326) drains dirty
//! deriveds via a slotmap-iteration-order fixed-point loop (the re-collect
//! loop at graph.rs:371-417): on every inner pass it collects ALL dirty
//! deriveds in `SlotMap::iter` (ascending-slot) order, runs them, and
//! re-collects. There is NO dependency ordering. When slotmap slot reuse
//! reverses the "creation order ≈ dependency order" approximation the loop
//! silently relies on, an ACYCLIC fan+chain re-dirties its own tail once
//! per pass; the tail's per-flush `iter_count` crosses `FLUSH_ITER_CAP = 8`
//! (graph.rs:109) at pass 9, and `SignalRuntime::flush` (runtime.rs:150)
//! reports a FALSE "cycle detected" debug panic (runtime.rs:160-166) on a
//! graph that has no cycle. This witness asserts the graph CONVERGES — so
//! it is RED at that spurious panic today.
//!
//! **Shape.** A "fan + chain" — `c1 = s`, `c_i = s + c_{i-1} + 1`
//! (depth 12). Every node ALSO reads the source directly, so one `s.set`
//! dirties ALL 12 deriveds at once, which is what creates the per-pass
//! re-dirty pressure on the tail. Closed form: `c_i = i*s + (i-1)`, so the
//! depth-12 tail converges to `N*s + (N-1)` (`tail_closed_form`).
//!
//! **Why the adversarial half is deterministic, not flaky.** `SignalScope`
//! teardown sweeps the placeholder deriveds in CREATION order
//! (scope.rs:158: `for comp_key in &scope.computations`). slotmap's free
//! list is LIFO (vendored basic.rs `remove_from_slot` pushes the freed slot
//! onto `free_head`; `try_insert_with_key` pops `free_head` first), so the
//! last-freed (highest-index) slot is reused FIRST. Rebuilding the chain
//! front-to-back into those recycled slots therefore assigns strictly
//! DESCENDING slot indices, and `SlotMap::iter` (ascending) visits the
//! chain TAIL-FIRST — exact reverse-dependency iteration order. Depth
//! 12 > 8 is necessary and sufficient for the false trip.
//!
//! **Band-aid-immunity (AP#15) — TWO independent oracles.** This witness
//! pins S4-G2 with two load-bearing observables, each closing a distinct
//! band-aid class:
//!
//!   1. **Converged tail VALUE** (`Signal::peek()` after the production
//!      `flush()`). The genuine spec-mandated downstream effect of a flush;
//!      no return-value / trace / proxy. A band-aid that suppressed the
//!      panic without actually converging the chain leaves the tail at a
//!      wrong intermediate value and STILL fails the `assert_eq!`.
//!
//!   2. **Per-node recompute count == 1** (the run-count oracle). Each of
//!      the 12 derived closures pushes its node-index into a shared
//!      `Rc<RefCell<Vec<usize>>>` spy on every recompute (the crate's
//!      established run-count idiom — cf.
//!      `spec_cycle_signal_of_signal_dynamic_self_edge.rs`'s
//!      `Rc<RefCell<Vec<i64>>>` runs log). The spy is cleared immediately
//!      before the load-bearing `s.set()` + `flush()`, so its post-flush
//!      contents count ONLY that single write round's recomputes. The
//!      adversarial half asserts every node recomputed EXACTLY ONCE — the
//!      literal S4-G2 invariant ("each derived recomputes at most once per
//!      round"). This oracle exists to defeat the band-aid the Part-2
//!      council surfaced: **widening the cap** (e.g.
//!      `cap = max(FLUSH_ITER_CAP, n_dirty_deriveds)`) greens the VALUE
//!      oracle alone, because the slotmap fixed point still converges to
//!      the correct closed form — it just consumes 12 re-runs per tail
//!      node to get there. Under that cheat the run-count oracle observes
//!      MANY recomputes per node and stays RED; only a genuine
//!      dependency-ordered (Kahn) round, which runs each acyclic node
//!      exactly once, satisfies BOTH oracles. The cap-widening fixed point
//!      cannot green this test.
//!
//! **Greenability (P4.14.2) — by EITHER mechanism named in the INDEX
//! registry.** Kahn-ranking the dirty subgraph (deps graph.rs:67 +
//! subscribers graph.rs:49 + the new `output` back-link) so each
//! static-dep acyclic derived runs once per round makes the fan+chain
//! converge with **`iter_count == 1` per node** — which is exactly what
//! the run-count oracle measures — AND lands the correct closed-form tail
//! value. Both oracles flip GREEN with ZERO test edits. A cap-widened
//! fixed point (the surfaced cheat) flips the VALUE oracle GREEN but
//! leaves the run-count oracle RED, so it is NOT a conforming fix.
//!
//! **AP#18 revert-replay.** After P4.14.2 greens this, reverting the
//! Kahn-ordering wiring (restoring the graph.rs:371-417 slotmap-order
//! fixed point) MUST re-RED it — at the false-cycle panic if the cap is
//! left at 8, or at the run-count oracle if the revert instead widens the
//! cap.
//!
//! **CI note: RED until P4.14.2.** This test lands un-`#[ignore]`'d and
//! STAYS RED until the P4.14.2 execution card wires the production fix. Do
//! NOT add `#[ignore]`, delete it, comment it out, or weaken/invert its
//! assertions. Its RED status is the point, not a CI failure to fix.
//!
//! **Today's RED point is the panic, NOT the run-count assert.** The
//! adversarial `flush()` panics ("cycle detected", runtime.rs:160-166)
//! BEFORE the spy or the converged value can be read — so today this test
//! is RED for the genuine false-cycle reason and the run-count oracle is
//! latent (it becomes observable only once P4.14.2 removes the false
//! panic). The control half DOES reach its run-count assert today (it
//! never panics) and confirms the exactly-once invariant already holds for
//! the creation-order build.
//!
//! **Registry.** `docs/build/phase4.14/INDEX.md` (card P4.14.1;
//! greened by P4.14.2). Source promoted verbatim (assertion inverted) from
//! the Part-1 review witness preserved at
//! `docs/ARCHITECTURE_S4_DRAFT_REVIEW.md` §2:167-277, then extended with
//! the run-count oracle per the Part-2 council ruling.
//!
//! **Profile.** `#[cfg(debug_assertions)]`-gated (matches the original):
//! the false trip is the DEBUG panic path. Under release the cap silently
//! breaks (runtime.rs:171-177), so there is no panic to invert — the
//! convergence assertion would observe a wrong-but-non-panicking tail; the
//! gate keeps this witness on the debug arm where the violation is sharp.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.
//! The `assert_main_thread` OnceLock is process-global, so every
//! runtime-touching call routes through one persistent worker thread.

#![forbid(unsafe_code)]
use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// Chain depth — must exceed `FLUSH_ITER_CAP` (8) for the false positive.
const N: i64 = 12;

/// `c1 = s`; `c_i = s + c_{i-1} + 1`  ⇒  `c_i = i*s + (i-1)`.
fn tail_closed_form(s: i64) -> i64 {
    N * s + (N - 1)
}

/// The per-node recompute spy. Each derived closure pushes its OWN
/// node-index here every time it recomputes (the crate's run-count idiom —
/// cf. `spec_cycle_signal_of_signal_dynamic_self_edge.rs`'s
/// `Rc<RefCell<Vec<i64>>>`). Counting occurrences of each index after a
/// single `flush()` yields each node's per-flush recompute count — the
/// direct observable for S4-G2's "at most once per round".
type RecomputeSpy = Rc<RefCell<Vec<usize>>>;

/// Build the acyclic fan+chain over `s`. Purely functional reads — no
/// writes anywhere, so the graph is acyclic by construction.
///
/// Each node's closure records its node-index (`0..N`) into `spy` on every
/// recompute. This is read-only instrumentation: it changes neither the
/// graph shape (still no `Signal::set` anywhere in any closure → still
/// acyclic) nor the converged values (the recorded value is identical to
/// the original closure's). It is the run-count oracle's only hook.
fn build_chain(s: Signal<i64>, spy: &RecomputeSpy) -> Vec<ReadSignal<i64>> {
    let mut chain: Vec<ReadSignal<i64>> = Vec::new();
    {
        let spy = Rc::clone(spy);
        chain.push(derived({
            let s = s.clone();
            move || {
                spy.borrow_mut().push(0);
                s.get()
            }
        }));
    }
    for idx in 1..N as usize {
        let prev = chain.last().expect("non-empty").clone();
        let s = s.clone();
        let spy = Rc::clone(spy);
        chain.push(derived(move || {
            spy.borrow_mut().push(idx);
            s.get() + prev.get() + 1
        }));
    }
    chain
}

/// Count, from a post-flush spy log, how many times EACH of the `N` nodes
/// recomputed. `counts[i]` == number of recomputes of node `i`.
fn per_node_counts(spy: &RecomputeSpy) -> Vec<usize> {
    let mut counts = vec![0_usize; N as usize];
    for &idx in spy.borrow().iter() {
        counts[idx] += 1;
    }
    counts
}

/// S4-G2 — an acyclic depth-12 fan+chain MUST converge to its closed form
/// regardless of slot-reuse iteration order. RED until P4.14.2 (the
/// adversarial reverse-slot-order build falsely trips the cycle cap today).
#[test]
fn acyclic_fan_chain_converges_in_adversarial_slot_order() {
    on_main(|| {
        // `s` lives in the thread-local default scope so it survives the
        // control scope's teardown.
        let s = Signal::new(0_i64);

        // Shared run-count spy. Cloned OUT of every scope/flush closure so
        // its contents survive scope teardown AND a flush panic-unwind
        // (AP#15: the per-node recompute count is a load-bearing oracle).
        let spy: RecomputeSpy = Rc::new(RefCell::new(Vec::new()));

        // ── CONTROL: same acyclic shape, fresh slots (creation order ==
        //    slotmap iteration order). Converges without any cycle report
        //    — establishes the closed form, that the shape is acyclic, AND
        //    that the run-count oracle reads exactly-once on a build the
        //    shipped fixed point already converges correctly. GREEN today
        //    and after P4.14.2. ──
        {
            let scope = SignalScope::new();
            let tail_val = {
                let spy = Rc::clone(&spy);
                scope.run({
                    let s = s.clone();
                    move || {
                        let chain = build_chain(s.clone(), &spy);
                        let tail = chain.last().expect("non-empty").clone();
                        // Discard the registration-phase recomputes (each
                        // `derived()` runs its closure at creation) so the spy
                        // counts ONLY the measured write round below.
                        spy.borrow_mut().clear();
                        s.set(7);
                        SignalRuntime::flush(); // must NOT panic
                        tail.peek()
                    }
                })
            };
            assert_eq!(
                tail_val,
                tail_closed_form(7),
                "control: depth-12 acyclic fan+chain in creation order must \
                 converge to the closed form N*s+(N-1) — this establishes \
                 the graph is acyclic and the closed form is correct."
            );
            // RUN-COUNT ORACLE (control). Creation-order build: even the
            // shipped slotmap fixed point converges this in one pass, so
            // every node recomputes exactly once. Verified to hold today —
            // this is the GREEN baseline that proves the oracle is calibrated
            // (it does not over-fire on a correct one-round convergence).
            let counts = per_node_counts(&spy);
            assert_eq!(
                counts,
                vec![1_usize; N as usize],
                "control (run-count oracle): on the creation-order acyclic \
                 fan+chain each of the {N} nodes MUST recompute EXACTLY ONCE \
                 in the single write round (S4-G2, ARCH §4.3:1649 'each \
                 derived recomputes at most once per round'). Observed \
                 per-node recompute counts: {counts:?}."
            );
            // The control chain's 12 handles were dropped when `scope.run`'s
            // closure returned, queueing all 12 units (output cell + recompute)
            // on the reclaim graveyard in creation order.
        }
        // Retire them. A `derived` is owned by its HANDLE, not by the scope that
        // minted it (F-B, card B), so the scope drop above did NOT free the comp
        // slots — the graveyard drain does, and it is what arms this test's
        // adversarial precondition. Without this drain the control chain would
        // still be registered when the adversarial chain is built: the new
        // deriveds would get FRESH slots (no reverse-order recycling, so no
        // adversarial condition at all) AND the control chain would recompute
        // alongside them, doubling every per-node count. Draining here restores
        // exactly the state the test needs — 12 free comp slots whose LIFO free
        // list hands them back in DESCENDING index order.
        SignalRuntime::drain_graveyard();

        // ── ADVERSARIAL: identical acyclic graph, but each derived now
        //    lands in a recycled slot of strictly decreasing index, so
        //    `SlotMap::iter` visits in exactly REVERSE dependency order.
        //
        //    INVERTED from the Part-1 review witness: that witness asserted
        //    this half PANICS "cycle detected" (documenting the bug). Here
        //    we assert it CONVERGES to the same closed form, with NO panic
        //    — the spec-mandated S4-G2 behavior. RED today: the shipped
        //    slotmap-order fixed point (graph.rs:371-417) false-trips the
        //    cap and the debug flush panics. GREEN after P4.14.2's
        //    Kahn-ordered rounds run each acyclic derived once per round. ──
        // The adversarial spy starts empty for this round (it was last read
        // by the control assert; clear OUT here too so even an uncleared
        // residue could not bias the count).
        spy.borrow_mut().clear();

        let scope = SignalScope::new();
        let tail_val = {
            let spy = Rc::clone(&spy);
            scope.run(move || {
                let chain = build_chain(s.clone(), &spy);
                let tail = chain.last().expect("non-empty").clone();

                // Discard the registration-phase recomputes so the spy
                // counts ONLY the measured write round below.
                spy.borrow_mut().clear();

                s.set(1_000_000);
                // RED today: this `flush()` panics "cycle detected" on the
                // acyclic graph. We call it directly (NOT under
                // catch_unwind) so the spurious panic propagates to the test
                // as a FAILURE — the genuine RED. Because it unwinds HERE,
                // neither the value assert nor the run-count oracle below is
                // reached today; the panic IS today's RED point. Once
                // P4.14.2 removes the false panic, this returns and BOTH
                // oracles run.
                SignalRuntime::flush(); // RED: false "cycle detected" panic today
                tail.peek()
            })
        };

        // ORACLE 1 — LOAD-BEARING (AP#15): the real converged tail value
        // read back from the production signal after the production flush.
        // A band-aid that merely stopped the panic without converging the
        // chain leaves this at a wrong intermediate value and STILL fails
        // here.
        assert_eq!(
            tail_val,
            tail_closed_form(1_000_000),
            "S4-G2 (RED until P4.14.2): the depth-12 acyclic fan+chain \
             rebuilt into LIFO-recycled (reverse-dependency-order) slots \
             MUST converge to the same closed form N*s+(N-1) as the \
             control — slot-reuse iteration order is not a graph property. \
             Today the slotmap-order fixed point (graph.rs:371-417) \
             false-trips FLUSH_ITER_CAP=8 and flush panics 'cycle detected' \
             on this acyclic graph (runtime.rs:160-166)."
        );

        // ORACLE 2 — LOAD-BEARING (AP#15), the run-count oracle: every node
        // recomputed EXACTLY ONCE in the single adversarial write round.
        // This is the literal S4-G2 invariant ("each derived recomputes at
        // most once per round"). It exists to defeat the cap-widening cheat
        // (cap = max(FLUSH_ITER_CAP, n_dirty_deriveds)): that band-aid greens
        // ORACLE 1 (the slotmap fixed point still converges to the correct
        // closed form) but consumes up to N re-runs per tail node to get
        // there, so it leaves counts like [1, 2, …, 12] here and STAYS RED.
        // Only a dependency-ordered (Kahn) round — which runs each acyclic
        // node once — satisfies this with `[1; N]`.
        let counts = per_node_counts(&spy);
        assert_eq!(
            counts,
            vec![1_usize; N as usize],
            "S4-G2 run-count oracle (RED until P4.14.2): in the adversarial \
             reverse-slot-order write round each of the {N} acyclic nodes \
             MUST recompute EXACTLY ONCE (ARCH §4.3:1649 'each derived \
             recomputes at most once per round, regardless of graph depth, \
             creation order, or slot reuse'). A cap-widened fixed point \
             converges the VALUE but re-runs tail nodes many times and \
             leaves this RED; only Kahn-ordered rounds (P4.14.2) green it. \
             Observed per-node recompute counts: {counts:?}."
        );
    });
}
