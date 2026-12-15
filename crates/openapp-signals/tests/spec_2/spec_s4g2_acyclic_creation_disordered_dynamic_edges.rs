//! ════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — DO NOT "FIX", DELETE, OR `#[ignore]` THIS TEST.
//! ════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase4.14 P4.14.2.**
//!
//! Third S4-G2 RED witness (council round-2 deliverable). It closes the
//! `creation-index pre-sort` / `reverse-if-descending` cheat the design
//! council flagged against the first two RED witnesses
//! (`spec_s4g2_acyclic_fan_chain_adversarial_slot_order.rs`,
//! `spec_property_s4g2_random_dag_slot_churn.rs`): in BOTH of those the
//! fan+chain is built strictly front-to-back, so creation order ==
//! dependency order, and a maker can green them WITHOUT real
//! dependency-ordered scheduling — by sorting the dirty-derived collect by a
//! monotonic creation counter, or by reversing the slot-order collect iff the
//! slot indices are strictly descending. Both are non-conformant: ARCH §4.3
//! S4-G2 (`docs/ARCHITECTURE.md` §4.3 — "each derived recomputes at most once
//! per round, regardless of graph depth, creation order, or slot reuse")
//! quantifies over creation order TOO, and the supported
//! `Signal`-of-`Signal` rewire (`§4.3` cycle-detection paragraph; the
//! per-run-resubscribe mechanism `seam_p3_2_derived_resubscribes_on_inner_signal.rs`
//! pins) constructs acyclic graphs where an EARLIER-created derived depends
//! on a LATER-created one. This witness IS exactly that graph.
//!
//! **Shape (acyclic, creation order == REVERSE dependency order).** A depth-12
//! fan+chain over a single `source`, but the chain links are routed via
//! per-link `Signal<Option<Signal<i64>>>` indirection cells onto
//! LATER-created deriveds, so dependency depth runs OPPOSITE to creation
//! order:
//! ```text
//!   d[i] = source + d[i+1] + 1   (0 <= i < N-1)   via slot[i] -> Some(d[i+1])
//!   d[N-1] = source                                 (slot[N-1] stays None)
//! ```
//! `d[0]` is created FIRST but is the DEEPEST node (reads through the whole
//! chain); `d[N-1]` is created LAST but depends only on `source`. Every node
//! ALSO reads `source` directly (the fan edge), so ONE `source.set` +
//! `flush()` broadcast-dirties ALL 12 deriveds at once — the per-pass
//! re-dirty pressure the false cycle feeds on. Closed form (identical to the
//! sibling fan+chain): `d[N-1-k] = (k+1)*source + k`, so the deepest node
//! `d[0]` converges to `N*source + (N-1)` (`deepest_closed_form`).
//!
//! The edges `d[i] -> d[i+1]` are NOT discovered during the asserted flush —
//! they are recorded by INCREMENTAL pre-flushes during setup (one edge per
//! flush, tail-first, each dirtying only the single node it wires, so no
//! cascade and no cap pressure during recording). By the time the asserted
//! `source.set` + `flush()` runs, every `d[i]`'s recorded dep set already
//! contains `{source, slot[i], d[i+1].output}` and is STABLE. This is
//! deliberately the S4-G2 "as-of-round-start tracked deps" case (the
//! council-ordered qualifier) — it does NOT exercise the dynamic-discovery
//! corner; the Kahn rank has fully visible, static edges to order by.
//!
//! **The gap (RED reason).** `flush_graph` (graph.rs:326) drains dirty
//! deriveds via a `SlotMap::iter` (ascending-slot) fixed-point loop
//! (graph.rs:371-417) with NO dependency ordering. This graph is built into
//! FRESH ascending slots (no scope-drop churn before the build), so slot
//! order == creation order == REVERSE dependency order: `SlotMap::iter`
//! visits `d[0]` (deepest) FIRST and `d[N-1]` (source-only) LAST. Each pass
//! corrects one chain level while re-dirtying everything above it; the
//! deepest node's per-flush `iter_count` crosses `FLUSH_ITER_CAP = 8`
//! (graph.rs:109) at pass 9, and `SignalRuntime::flush` (runtime.rs:150)
//! debug-`panic!`s a FALSE "cycle detected" (runtime.rs:160-166) on a
//! provably acyclic graph. RED today at that spurious panic.
//!
//! **Why creation-index sort AND reverse-if-descending BOTH leave it RED.**
//!   - *Creation-index (monotonic-counter) sort.* Sorting the dirty collect
//!     ascending by creation counter yields `d[0], d[1], …, d[N-1]` — which
//!     here is REVERSE dependency order (the chain depends backwards). So the
//!     creation-sort cheat schedules the deepest node FIRST against a stale
//!     tail: the exact bad order the slot-order loop already trips on. Still
//!     RED. (The first two witnesses build front-to-back, so creation-sort
//!     greens THEM — that is the cheat this witness is built to defeat.)
//!   - *Reverse-if-descending.* The build uses FRESH ascending slots, so the
//!     slot indices in the collect are strictly ASCENDING, not descending;
//!     the `reverse iff strictly-descending` guard never fires, the collect
//!     is NOT reversed, and the loop iterates `d[0] … d[N-1]` in the bad
//!     (reverse-dependency) order. Still RED. (Fresh ascending slots are the
//!     load-bearing setup choice — a scope-drop-churned build would hand the
//!     reversal cheat the descending order it looks for.)
//!   - *Count-scaled cap.* Raising `FLUSH_ITER_CAP` with node count would let
//!     the bad-order fixed point grind to convergence WITHOUT real ordering —
//!     no panic, but each node re-runs many times. The per-node exactly-once
//!     spy (below) asserts each dirty derived recomputes AT MOST ONCE in the
//!     asserted flush, so a count-scaled cap fails the spy bound. Still not
//!     green by that cheat.
//!   - The PLANNED Kahn fix greens it: with the dep edges `d[i] -> d[i+1]`
//!     visible in the recorded dep set at sort time (deps graph.rs:67 +
//!     subscribers graph.rs:49 + the new `output` back-link), a Kahn rank
//!     schedules `d[N-1]` first … `d[0]` last — true dependency order — so
//!     each acyclic derived runs once (iter_count == 1) and the chain
//!     converges with no cap trip.
//!
//! **Band-aid-immunity (AP#15).** Two genuine downstream observables, no
//! proxy: (1) the deepest node's REAL converged value read back via
//! `Signal::peek()` after the production `flush()` — a band-aid that merely
//! suppressed the panic without converging the chain leaves `d[0]` at a wrong
//! intermediate value and STILL fails the `assert_eq!`; (2) the per-node
//! recompute spy (an `Rc<RefCell<Vec<usize>>>` each `d[i]` pushes `i` into,
//! cloned OUT of the flush closure so it survives a panic-unwind) asserts
//! each node ran at most once in the asserted flush — defeating the
//! count-scaled-cap cheat. Neither is a return value, trace record, or
//! `has_pending` proxy.
//!
//! **Greenability (P4.14.2).** Kahn-ranking the dirty subgraph by the
//! statically-recorded dep edges runs each acyclic derived exactly once per
//! round, in dependency order, REGARDLESS of creation order or slot index →
//! the deepest node converges to `N*source + (N-1)` with each node's
//! `iter_count == 1` → this test flips GREEN with ZERO test edits.
//!
//! **AP#18 revert-replay.** After P4.14.2 greens this, reverting the
//! Kahn-ordering wiring (restoring the graph.rs:371-417 slotmap-order fixed
//! point) MUST re-RED it at this same convergence assertion / spurious panic.
//!
//! **CI note: RED until P4.14.2.** This test lands un-`#[ignore]`'d and STAYS
//! RED until the P4.14.2 execution card wires the production fix. Do NOT add
//! `#[ignore]`, delete it, comment it out, or weaken/invert its assertions.
//! Its RED status is the point, not a CI failure to fix.
//!
//! **Registry.** `docs/build/phase4.14/INDEX.md` (card P4.14.1, council
//! round-2 third RED witness; greened by P4.14.2).
//!
//! **Profile.** `#[cfg(debug_assertions)]`-gated (matches the two sibling RED
//! witnesses): the false trip is the DEBUG panic path. Under release the cap
//! silently breaks (runtime.rs:171-177), so there is no panic to invert — the
//! convergence assertion would observe a wrong-but-non-panicking deepest node;
//! the gate keeps this witness on the debug arm where the violation is sharp.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.
//! The `assert_main_thread` OnceLock is process-global, so every
//! runtime-touching call routes through one persistent worker thread.

#![forbid(unsafe_code)]
use std::cell::RefCell;
use std::rc::Rc;

// `slot[i]` is `Signal<Option<Signal<i64>>>`. A signal handle is `Debug` (it
// prints its identity and reads nothing), so the writes are the
// value-carrying inherent `Signal::<T: Debug>::set`; the trace payload names
// the inner handle, which this test never reads. This is the same supported
// rewire idiom `spec_cycle_signal_of_signal_dynamic_self_edge.rs` and
// `seam_p3_2_derived_resubscribes_on_inner_signal.rs` use.
use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// Chain depth — must exceed `FLUSH_ITER_CAP` (8) for the false positive.
const N: usize = 12;

/// Deepest-node closed form. `d[N-1] = source`; `d[i] = source + d[i+1] + 1`
/// for `i < N-1`, so `d[N-1-k] = (k+1)*source + k`. The deepest node `d[0]`
/// is `k = N-1`: `d[0] = N*source + (N-1)`.
fn deepest_closed_form(source: i64) -> i64 {
    (N as i64) * source + (N as i64 - 1)
}

/// S4-G2 — a depth-12 ACYCLIC fan+chain whose dependency order is the REVERSE
/// of its creation order (links routed onto LATER-created deriveds via
/// `Signal<Option<Signal<i64>>>`, built into FRESH ASCENDING slots) MUST
/// converge to its closed form, each node running at most once. RED until
/// P4.14.2: the slot-order fixed point visits the deepest node first against a
/// stale tail and falsely trips the cycle cap.
#[test]
fn acyclic_creation_disordered_chain_converges_via_dynamic_edges() {
    on_main(|| {
        // `source` lives in the thread-local default scope so it outlives the
        // explicit scope below (and is owned independently of the chain).
        let source = Signal::new(0_i64);

        // Per-node recompute spy. Each `d[i]` pushes `i` on every recompute.
        // Cloned OUT of the flush closure so the counts survive a debug
        // panic-unwind (AP#15: the per-node run counts are a load-bearing
        // observable for the count-scaled-cap cheat).
        let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
        let spy_out = Rc::clone(&spy);

        let scope = SignalScope::new();
        let deepest_val = scope.run(|| {
            // ── Build the deriveds in creation order d[0], d[1], …, d[N-1]
            //    into FRESH ascending slots. Each reads `source` directly
            //    (the fan edge) plus, if its slot is Some, the LATER-created
            //    derived the slot points at (+1). At build time every slot is
            //    None, so the graph is a pure fan (no chain edges yet) and
            //    acyclic; the chain edges are wired below. ──
            let slots: Vec<Signal<Option<ReadSignal<i64>>>> =
                (0..N).map(|_| Signal::new_shared_payload(None)).collect();

            let mut chain: Vec<ReadSignal<i64>> = Vec::with_capacity(N);
            for (i, slot_i) in slots.iter().cloned().enumerate() {
                let spy_i = Rc::clone(&spy);
                let source = source.clone();
                let d = derived(move || {
                    let v = match slot_i.get() {
                        // Routed at a LATER-created derived: source + d[i+1] + 1.
                        Some(inner) => source.get() + inner.get() + 1,
                        // Tail (or pre-wire): reads source only.
                        None => source.get(),
                    };
                    spy_i.borrow_mut().push(i);
                    v
                });
                chain.push(d);
            }

            // Settle the registration fan once (all slots None → each d == 0
            // at source == 0). No chain edges recorded yet.
            SignalRuntime::flush();

            // ── Wire the chain edges TAIL-FIRST, one per flush. Setting
            //    `slot[i]` dirties ONLY d[i] (it is the sole subscriber of
            //    slot[i]); the flush re-runs d[i] exactly once, which reads
            //    slot[i] -> Some(d[i+1]) and records the edge d[i] -> d[i+1].
            //    Because we wire in DECREASING i, d[i-1] is not yet subscribed
            //    to d[i] when d[i]'s value changes, so there is NO cascade and
            //    NO cap pressure during recording. After this loop every
            //    d[i]'s dep set is the STABLE static set {source, slot[i],
            //    d[i+1].output}. ──
            for i in (0..N - 1).rev() {
                let next = chain[i + 1].clone();
                slots[i].set(Some(next));
                SignalRuntime::flush();
            }

            // Drop the registration / edge-recording recompute markers so the
            // spy counts ONLY the asserted final flush.
            spy.borrow_mut().clear();

            let deepest = chain[0].clone();

            // ── The asserted round. One source write broadcast-dirties all 12
            //    deriveds (each reads source directly). The dep edges are
            //    already recorded and stable; the Kahn fix has full static
            //    visibility to order by. ──
            source.set(1_000_000);
            // RED today: this `flush()` panics "cycle detected" on the acyclic
            // graph (the slot-order loop visits the deepest node first against
            // a stale tail, the deepest node's iter_count crosses
            // FLUSH_ITER_CAP=8). Called directly (not caught) so the spurious
            // panic propagates to the test as the genuine RED — exactly as the
            // sibling fan+chain witness does. The load-bearing assertions
            // below pin correctness once the panic is gone.
            SignalRuntime::flush(); // RED: false "cycle detected" panic today

            deepest.peek()
        });

        // LOAD-BEARING (AP#15): the real converged DEEPEST value read back
        // from the production signal after the production flush. A band-aid
        // that merely stopped the panic without converging the chain leaves
        // this at a wrong intermediate value and STILL fails here.
        assert_eq!(
            deepest_val,
            deepest_closed_form(1_000_000),
            "S4-G2 (RED until P4.14.2): a depth-{N} ACYCLIC fan+chain whose \
             dependency order is the REVERSE of its creation order (links \
             routed via Signal<Option<Signal<i64>>> onto LATER-created \
             deriveds, built into fresh ascending slots) MUST converge to the \
             deepest-node closed form N*source+(N-1). Today the slot-order \
             fixed point (graph.rs:371-417) visits the deepest node first \
             against a stale tail, false-trips FLUSH_ITER_CAP=8, and flush \
             panics 'cycle detected' (runtime.rs:160-166). Creation-index \
             sort and reverse-if-descending BOTH leave this RED (creation \
             order == reverse dependency order; slots are ascending)."
        );

        // LOAD-BEARING (AP#15, count-scaled-cap defeat): in the asserted
        // flush each of the 12 dirty deriveds must recompute AT MOST ONCE.
        // A cheat that merely raised the cap with node count would let the
        // bad-order fixed point grind to convergence with many re-runs per
        // node; the Kahn fix runs each exactly once. (Unreached today: the
        // flush above panics first — this guards the GREEN direction.)
        let log = spy_out.borrow();
        let mut per_node = [0usize; N];
        for &i in log.iter() {
            per_node[i] += 1;
        }
        let offenders: Vec<(usize, usize)> = per_node
            .iter()
            .enumerate()
            .filter(|&(_, &c)| c > 1)
            .map(|(i, &c)| (i, c))
            .collect();
        assert!(
            offenders.is_empty(),
            "S4-G2 once-per-round: every dirty derived must recompute at most \
             once in the asserted flush; (node_idx, recomputes) over-runners \
             = {offenders:?}. A count-scaled cap that converged the bad-order \
             fixed point WITHOUT real dependency ordering would re-run nodes \
             many times and trip this — only the Kahn rank (each acyclic \
             derived once per round) satisfies both this and the value \
             assertion."
        );
    });
}
