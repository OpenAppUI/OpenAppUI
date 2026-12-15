//! SPEC WITNESS (GREEN today) — S4-G2 once-per-node invariant for a PURE
//! derived chain, pinned across BOTH slotmap iteration orders.
//!
//! # Property
//!
//! A **pure chain** — `c1 = s + 1`, `c_i = c_{i-1} + 1` (only `c1` reads
//! the source `s`; every other link reads ONLY the layer below it) — at
//! depth `FLUSH_ITER_CAP + 4 = 12`, built BOTH in creation order AND in
//! LIFO-recycled-slot reverse order, converges to the closed form
//! `c_N = s + N` with NO "cycle detected" panic, in BOTH orders.
//!
//! Closed form: `c1 = s + 1`, and each subsequent link adds 1, so after a
//! depth-`N` chain `c_N = s + N`.
//!
//! # Why this is GREEN today (and what it guards)
//!
//! This pins the §4.3 **S4-G2 corollary** ("a derived-only acyclic graph
//! (no effect writes) always converges in one round and can never be
//! reported as a cycle", `docs/ARCHITECTURE.md:1649`) for the *pure-chain*
//! shape — the shape the §4.6 deviation ledger (`docs/ARCHITECTURE.md:1707`)
//! explicitly exempts: "a *pure* chain never trips the cap in any order,
//! since dirtiness ripples one level per pass and each node runs once."
//!
//! In the shipped fixed-point flush (`src/graph.rs:371-417`), one `s.set`
//! dirties ONLY `c1` (the sole reader of `s`). The inner derived-fixpoint
//! loop then ripples the dirty front exactly one level per pass: pass 1
//! runs `c1` (which re-dirties `c2` via memo-changed notify), pass 2 runs
//! `c2`, and so on — each node runs EXACTLY ONCE, so no node's per-flush
//! `iter_count` ever exceeds 1, let alone `FLUSH_ITER_CAP = 8`. This holds
//! regardless of slotmap iteration order: because each link depends ONLY on
//! its immediate predecessor (single-length paths, no fan edge from the
//! source), reversing iteration order cannot re-dirty an already-run node.
//! Contrast the FAN+chain witness
//! (`spec_s4g2_acyclic_fan_chain_adversarial_slot_order.rs`), where every
//! node also reads `s` (multi-length paths) and reverse iteration order
//! DOES falsely trip the cap — that one is RED until P4.14.2.
//!
//! This witness is the **regression guard** for P4.14.2's once-per-node
//! invariant: when the Kahn-ordered rounds land and green the fan+chain
//! witness, the pure chain must STAY converging in one node-run each. A
//! mechanism that (mis)greened the fan+chain by, say, exempting deriveds
//! from `iter_count` metering would still pass this test — but a mechanism
//! that broke per-node single-run accounting (re-running an already-clean
//! node) would surface here as a cap trip on the deeper-than-cap pure
//! chain. It also stands today as a control proving the cap is NOT trivially
//! generous: depth 12 > cap 8 means a flush that wrongly re-ran the WHOLE
//! chain each pass would cross the cap and panic.
//!
//! # Band-aid immunity (AP#15)
//!
//! The load-bearing observable is the REAL converged tail value
//! (`tail.peek()`), checked against the independently-computed closed form
//! `s + N` — a torn/stale intermediate would fail the equality. The
//! corroborating observable is that `SignalRuntime::flush()` did NOT panic
//! (a false cycle trip would unwind it). Neither is a return-value, trace,
//! or fire-count proxy.
//!
//! # AP#9 — the concrete mutation that flips this test RED
//!
//! Make the pure-chain links read the source directly so they become a
//! FAN+chain (the §4.6-deviating multi-path shape). In this file, change
//! the chain builder's link closure from
//! `derived(move || prev.get() + 1)` to
//! `derived(move || s.get() + prev.get() + 1)` (and rebuild the closed form
//! to `c_N = N*s + (N-1)`). The ADVERSARIAL (reverse-slot-order) half then
//! panics "cycle detected" at depth 12 under today's slotmap-order flush —
//! exactly the bug the sibling fan+chain RED witness pins. (Equivalently, a
//! PRODUCTION mutation: deleting the per-flush `iter_count = 0` reset at
//! `src/graph.rs:339-341`, or shrinking `FLUSH_ITER_CAP` below the chain
//! depth at `src/graph.rs:109`, makes even the pure chain cross the cap and
//! panic — i.e. the cap is genuinely metering this chain, not vacuously
//! satisfied.)
//!
//! # Harness
//!
//! Singleton-worker `on_main` (mirrors the crate convention, e.g.
//! `harden_flush-coalesce-cycles_cycle_cap_debug_bounded_reruns.rs`); run
//! with `-- --test-threads=1`. `#[cfg(debug_assertions)]`-gated so the
//! "no panic" assertion observes the debug cycle-panic path (release would
//! `log::error!` and break out without unwinding).

#![forbid(unsafe_code)]

use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// Chain depth — `FLUSH_ITER_CAP + 4 = 12`. Strictly greater than the
/// cap (8) so a flush that wrongly re-ran the whole chain each pass would
/// cross the cap and panic; a correct one-node-run-per-pass flush stays
/// well under it (each node's `iter_count` peaks at 1).
const N: i64 = 12;

/// Closed form for the PURE chain tail: `c1 = s + 1`, each link adds 1,
/// so `c_N = s + N`.
fn tail_closed_form(s: i64) -> i64 {
    s + N
}

/// Build the acyclic PURE chain over `s`. ONLY `c1` reads the source;
/// every subsequent link reads ONLY its immediate predecessor — no fan
/// edge from the source. Purely functional reads, no writes, so the graph
/// is acyclic by construction.
fn build_pure_chain(s: Signal<i64>) -> Vec<ReadSignal<i64>> {
    let mut chain: Vec<ReadSignal<i64>> = Vec::new();
    chain.push(derived(move || s.get() + 1));
    for _ in 1..N {
        let prev = chain.last().expect("non-empty chain").clone();
        chain.push(derived(move || prev.get() + 1));
    }
    chain
}

#[test]
fn pure_chain_converges_in_creation_order_and_reverse_slot_order() {
    on_main(|| {
        // `s` lives in the thread-local default scope so it survives the
        // first chain's scope teardown (load-bearing: the teardown is what
        // recycles slots for the adversarial half).
        let s = Signal::new(0_i64);

        // ── ORDER A: creation order == slotmap iteration order (fresh
        //    slots). Must converge to the closed form with no panic. ──
        {
            let scope = SignalScope::new();
            let tail_a = scope.run({
                let s = s.clone();
                move || {
                    let chain = build_pure_chain(s.clone());
                    let tail = chain.last().expect("non-empty chain").clone();
                    s.set(7);
                    // Must NOT panic. A false cycle trip would unwind here.
                    SignalRuntime::flush();
                    tail.peek()
                }
            });
            assert_eq!(
                tail_a,
                tail_closed_form(7),
                "ORDER A (creation order): the depth-{N} PURE chain must \
                 converge to the closed form c_N = s + N = {}; observed {}",
                tail_closed_form(7),
                tail_a,
            );
            // Scope drop sweeps the 12 deriveds in creation order; slotmap's
            // LIFO free list now hands those slots back in DESCENDING index
            // order to the next inserts — the adversarial setup.
        }

        // ── ORDER B: identical PURE-chain shape, but each derived now lands
        //    in a recycled slot of strictly decreasing index, so
        //    `SlotMap::iter` (ascending) visits the chain TAIL-FIRST —
        //    exactly REVERSE dependency order. The fan+chain witness panics
        //    here; the pure chain must STILL converge with no panic, because
        //    single-length predecessor edges cannot re-dirty an already-run
        //    node regardless of iteration order. ──
        let scope = SignalScope::new();
        let tail_b = scope.run(|| {
            let chain = build_pure_chain(s.clone());
            let tail = chain.last().expect("non-empty chain").clone();
            s.set(1_000_000);
            // Must NOT panic in reverse slot order either.
            SignalRuntime::flush();
            tail.peek()
        });
        assert_eq!(
            tail_b,
            tail_closed_form(1_000_000),
            "ORDER B (reverse slot order): the depth-{N} PURE chain rebuilt \
             into LIFO-recycled slots must STILL converge to c_N = s + N = \
             {}, never tripping the cap — single-length predecessor edges \
             ripple one level per pass and each node runs exactly once, \
             independent of slotmap iteration order; observed {}",
            tail_closed_form(1_000_000),
            tail_b,
        );
    });
}
