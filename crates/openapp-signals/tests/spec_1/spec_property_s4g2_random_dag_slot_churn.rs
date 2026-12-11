//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — EXPECTED TO FAIL until phase4.14 P4.14.2           ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! P4.14.1 deliverable #3 — S4-G2 (each derived runs at most once per
//! round, *regardless of creation order or slot reuse*) + S4-G0 (each
//! derived equals its pure recompute) over a RANDOM acyclic DAG whose
//! slot assignment has been deliberately CHURNED via build / scope-drop /
//! rebuild.
//!
//! ## What this pins
//!
//! The existing `spec_property_derived_equals_pure_recompute_random_dag.rs`
//! oracle is GREEN because (a) it never churns slots and (b) its derived
//! nodes only read *prior-layer* signals — so a single source write does
//! NOT broadcast-dirty the whole subgraph. This witness strengthens that
//! property along exactly the axis ARCH §4.3 S4-G2 (ARCHITECTURE.md:1649:
//! "each derived recomputes at most once per round, regardless of graph
//! depth, creation order, or slot reuse") guarantees but the shipped
//! fixed-point loop does NOT honor:
//!
//!   1. Every derived ALSO reads the single source directly (a "fan"
//!      edge), so one `source.set(..)` + `flush()` dirties the entire
//!      derived subgraph at once — the re-dirty pressure that exposes the
//!      order sensitivity (cf. the Part-1 review witness, which proved a
//!      PURE chain never trips but a fanned chain does:
//!      docs/ARCHITECTURE_S4_DRAFT_REVIEW.md:183-186).
//!   2. The DAG is built in a control `SignalScope`, that scope is
//!      DROPPED (its computations are swept in creation order,
//!      scope.rs:158), then the identical DAG is rebuilt. slotmap's free
//!      list is LIFO, so the rebuilt nodes land in strictly DESCENDING
//!      slot indices and `SlotMap::iter` (ascending) visits them in
//!      reverse dependency order
//!      (docs/ARCHITECTURE_S4_DRAFT_REVIEW.md:279-287).
//!
//! Under reverse-dependency iteration, the shipped inner fixed-point loop
//! (graph.rs:371-417) corrects only one chain level per pass while
//! re-dirtying everything above it. The tail derived's per-flush
//! `iter_count` (bumped graph.rs:395, tripped >FLUSH_ITER_CAP=8 at
//! graph.rs:396-397) crosses the cap once the fanned chain is deeper than
//! 8 — producing a FALSE "cycle detected" debug panic
//! (runtime.rs:160-166) on a provably acyclic graph.
//!
//! ## Why RED today / why GREEN after P4.14.2
//!
//! GAP: crates/openapp-signals/src/graph.rs:371-417 — the inner derived
//! fixed point iterates the computation slotmap in *slot order*, which the
//! shipped code silently assumes approximates dependency order. Slot reuse
//! (this witness) breaks that assumption, so an acyclic graph can exhaust
//! the per-computation re-run budget. P4.14.2 replaces the slot-order
//! collect with a Kahn rank over the dirty subgraph (deps graph.rs:67 +
//! subscribers graph.rs:49 + the new `ComputationCell` output back-link),
//! making each static-dep acyclic derived run exactly once per round
//! (iter_count == 1) → both the convergence (S4-G2) and the pure-recompute
//! oracle (S4-G0) hold under any slot order, and this proptest stops
//! finding a counterexample.
//!
//! ## Band-aid immunity (AP#15)
//!
//! The observables are GENUINE downstream effects, never proxies:
//!   - `flush()` is driven on the REAL production runtime; a false cycle
//!     surfaces as the spec-mandated debug panic, which `catch_unwind`
//!     converts into a recorded `Outcome::CyclePanic` (the genuine S4-G2
//!     violation), failing the property.
//!   - When flush DOES converge, every derived's REAL `.peek()` value is
//!     compared against an independently computed pure reference
//!     (`reference_eval`, zero graph access) — a stale / torn / mis-ordered
//!     result is caught (the S4-G0 oracle). No return value, bool flip, or
//!     `has_pending` proxy is consulted.
//!
//! ## AP#18 revert-replay
//!
//! After P4.14.2 greens this file, reverting the Kahn-ordered rounds
//! re-introduces the slot-order iteration and this proptest re-finds the
//! false-cycle counterexample → RED again. The file is the standing
//! regression pin for the ordering fix.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`.
//!
//! This is a repo-doctrine spec-RED pin (cf. `spec_red_arch-s4-signals.rs`).
//! It lands un-`#[ignore]`'d and STAYS RED until P4.14.2 greens it by
//! fixing production code — never by editing this file.
//!
//! Registry: docs/build/phase4.14/INDEX.md (card P4.14.1, deliverable #3).
//! CI note: RED until P4.14.2.
//!
//! ## Harness
//!
//! Singleton-worker `on_main` (process-global runtime pinned to the first
//! runtime-touching thread by the `assert_main_thread` OnceLock,
//! runtime.rs:47); run with `-- --test-threads=1`. The cycle-detection
//! debug panic this witness observes only exists in debug builds, so the
//! whole file is `#[cfg(debug_assertions)]`-gated (mirroring the Part-1
//! review witness).
//!
//! Determinism: a fixed `ProptestConfig` seed is pinned below and the
//! shrunk counterexample is printed via proptest's standard
//! `proptest-regressions` machinery + an explicit failure message that
//! echoes the offending plan, so the RED is reproducible.

#![forbid(unsafe_code)]

use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};
use proptest::prelude::*;

// ── Singleton-worker harness (the crate's binding convention; see
//    `spec_property_derived_equals_pure_recompute_random_dag.rs` and
//    `spec_scope_slotmap_key_reuse_no_stale_alias.rs`). ──

use openapp_test_worker::on_main;

// ── DAG model ──

/// A single derived node's recipe: an affine combination of *strictly
/// earlier* node values plus a per-node bias. EVERY node additionally
/// reads the single source directly (the fan edge), modelled by a
/// `source_coeff` — that fan is what creates the re-dirty pressure the
/// false cycle feeds on (a pure chain never trips: review witness
/// docs/ARCHITECTURE_S4_DRAFT_REVIEW.md:183-186).
#[derive(Clone, Debug)]
struct NodeRecipe {
    /// Coefficient on the single source signal (>= 1 ⇒ a live fan edge).
    source_coeff: i64,
    /// `(earlier_node_index, coefficient)` terms. `earlier_node_index`
    /// indexes the flat node list (node 0 == the source).
    terms: Vec<(usize, i64)>,
    bias: i64,
}

/// A full random acyclic DAG: one source (flat index 0) followed by
/// `recipes.len()` derived nodes, each referencing only strictly-earlier
/// nodes ⇒ acyclic by construction.
#[derive(Clone, Debug)]
struct DagPlan {
    recipes: Vec<NodeRecipe>,
}

/// Proptest strategy: <= 24 derived nodes, each with <= 4 deps drawn from
/// any strictly-earlier node, plus a guaranteed live source fan edge.
/// Small coefficients keep i64 well clear of overflow.
fn arb_dag() -> impl Strategy<Value = DagPlan> {
    // node count of *derived* nodes (1..=24 — exceeds FLUSH_ITER_CAP=8 so
    // the false cycle is reachable on deep chains)
    (1usize..=24)
        .prop_flat_map(|n_derived| {
            let mut strategies: Vec<BoxedStrategy<NodeRecipe>> = Vec::new();
            for i in 0..n_derived {
                // flat node index of this derived is `i + 1` (node 0 == the
                // source); it may reference any earlier node 0..=i.
                let n_earlier = i + 1; // includes the source (index 0)
                let recipe_strat = (
                    1i64..=3, // source_coeff (always a live fan edge)
                    proptest::collection::vec((0..n_earlier, -3i64..=3i64), 0..=4),
                    -5i64..=5i64,
                )
                    .prop_map(|(source_coeff, terms, bias)| NodeRecipe {
                        source_coeff,
                        terms,
                        bias,
                    })
                    .boxed();
                strategies.push(recipe_strat);
            }
            strategies
        })
        .prop_map(|recipes| DagPlan { recipes })
}

/// Pure reference: evaluate the source plus every derived node from the
/// current source value, in flat-node order. NO graph access — this is the
/// ground truth the runtime must match (S4-G0 oracle).
fn reference_eval(plan: &DagPlan, source: i64) -> Vec<i64> {
    let mut vals: Vec<i64> = vec![source]; // node 0 == source
    for recipe in &plan.recipes {
        let mut v = recipe.bias + recipe.source_coeff * source;
        for &(idx, k) in &recipe.terms {
            v += k * vals[idx];
        }
        vals.push(v);
    }
    vals
}

/// Build the live derived chain over `source` inside the *current* scope.
/// Returns the flat node handles (index 0 == the source). Each derived
/// reads the source directly (the fan edge) plus its earlier-node terms.
fn build_dag(plan: &DagPlan, source: Signal<i64>) -> Vec<ReadSignal<i64>> {
    let mut nodes: Vec<ReadSignal<i64>> = vec![source.read_only()];
    for recipe in &plan.recipes {
        let recipe = recipe.clone();
        let source = source.clone();
        let upstream = nodes.clone();
        let d = derived(move || {
            let mut v = recipe.bias + recipe.source_coeff * source.get();
            for &(idx, k) in &recipe.terms {
                v += k * upstream[idx].get();
            }
            v
        });
        nodes.push(d);
    }
    nodes
}

#[derive(Debug)]
enum Outcome {
    /// flush converged; carries any (node_idx, observed, expected)
    /// mismatches against the pure reference (empty == S4-G0 holds).
    Converged(Vec<(usize, i64, i64)>),
    /// flush debug-panicked — a false "cycle detected" on the acyclic DAG
    /// (the S4-G2 violation). Carries the panic message for diagnostics.
    CyclePanic(String),
}

/// Drive the production runtime for one churned trial:
///  1. build the DAG in a control scope; converge it once; DROP the scope
///     (LIFO-frees its slots in creation order).
///  2. rebuild the IDENTICAL DAG — the recycled slots land in descending
///     index order ⇒ reverse-dependency iteration.
///  3. one source write + flush.
///  4. observe: cycle panic (S4-G2 violated) OR the per-derived values vs
///     the pure reference (S4-G0).
///
/// The default thread-local scope owns `source`, so it survives the
/// control scope's teardown.
fn run_churned_trial(plan: &DagPlan, source_value: i64) -> Outcome {
    // `source` lives in the default scope so it outlives the control scope.
    let source = Signal::new(0_i64);

    // (1) Control build + converge + scope drop (churns the free list).
    {
        let control = SignalScope::new();
        control.run({
            let source = source.clone();
            move || {
                let _nodes = build_dag(plan, source.clone());
                source.set(1);
                SignalRuntime::flush();
            }
        });
        // `control` dropped here: its derived slots are freed LIFO.
    }
    // Quiesce the source back to a known state without touching the
    // (now-disposed) control nodes.
    source.set(0);
    SignalRuntime::flush();

    // (2) Adversarial rebuild into the recycled (descending) slots.
    let scope = SignalScope::new();
    scope.run(|| {
        let nodes = build_dag(plan, source.clone());

        // (3) one source write + flush — observe the genuine outcome.
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            source.set(source_value);
            SignalRuntime::flush();
        }));

        match caught {
            Err(panic) => {
                let msg = panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|x| x.to_string()))
                    .unwrap_or_else(|| "<non-string panic>".to_string());
                Outcome::CyclePanic(msg)
            }
            Ok(()) => {
                // (4) S4-G0 oracle: every derived equals its pure recompute.
                let expected = reference_eval(plan, source_value);
                let mut mismatches: Vec<(usize, i64, i64)> = Vec::new();
                for (node_idx, sig) in nodes.iter().enumerate() {
                    let observed = sig.peek();
                    if observed != expected[node_idx] {
                        mismatches.push((node_idx, observed, expected[node_idx]));
                    }
                }
                Outcome::Converged(mismatches)
            }
        }
    })
}

proptest! {
    // Default ChaCha RNG with a fixed source-file seed: proptest persists
    // any discovered counterexample to `proptest-regressions/` and prints
    // the seed line on failure (the standard proptest reproducibility
    // convention), and the shrunk failing plan is also echoed in the
    // assertion message below.
    #![proptest_config(ProptestConfig {
        cases: 96,
        ..ProptestConfig::default()
    })]

    #[test]
    fn s4g2_random_dag_converges_under_slot_churn(
        plan in arb_dag(),
        source_value in -16_i64..=16,
    ) {
        let plan_for_msg = plan.clone();
        let outcome = on_main(move || run_churned_trial(&plan, source_value));

        match outcome {
            Outcome::CyclePanic(msg) => {
                prop_assert!(
                    false,
                    "S4-G2 VIOLATED: an ACYCLIC random DAG (depth-{} fanned \
                     chain) falsely tripped the cycle guard under slot \
                     churn — flush debug-panicked: {msg:?}\n\
                     plan = {plan_for_msg:?}\n\
                     (RED until P4.14.2; gap graph.rs:371-417)",
                    plan_for_msg.recipes.len(),
                );
            }
            Outcome::Converged(mismatches) => {
                prop_assert!(
                    mismatches.is_empty(),
                    "S4-G0 VIOLATED: after flush every derived must equal \
                     its pure affine recompute over the current source; \
                     mismatches (node_idx, observed, expected) = {:?}\n\
                     plan = {:?}",
                    mismatches,
                    plan_for_msg,
                );
            }
        }
    }
}
