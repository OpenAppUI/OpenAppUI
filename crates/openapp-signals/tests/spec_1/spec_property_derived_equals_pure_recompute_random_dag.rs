//! W-a (R1) — Derived = pure recompute after flush, over a RANDOM layered DAG.
//!
//! Property (PLAN §8.2 #1; ARCH §4.5:1672; CRATES.md L884): after
//! `SignalRuntime::flush()` converges, EVERY derived signal's value equals
//! its pure function of the *current* source values. The existing
//! `diamond.rs` proptest pins this for a single hardcoded shape
//! (A → {B,C} → D). This widens the envelope to a proptest-generated
//! *layered DAG*: 2–4 derived layers, each node an affine combination
//! `Σ kᵢ·dep + b` of randomly-chosen prior-layer signals.
//!
//! The "exhaustive bar" gap this fills: random *shape + depth*, not one
//! fixed diamond. The substrate already satisfies R1 (topological flush
//! to a fixed point, graph.rs:371-417) — so this is GREEN-coverage,
//! widening proptest's structural reach over an already-correct runtime.
//!
//! Band-aid immunity (AP#15): the observable is each derived signal's REAL
//! `.peek()` value compared against an independently-computed pure
//! reference (`reference_recompute`) over the current sources — never a
//! return value, a flipped bool, or a `has_pending` proxy. The reference
//! is computed in-test with zero graph access, so a runtime that returned
//! a stale/torn value would be caught.
//!
//! Harness: singleton `on_main` worker (process-global runtime pinned to
//! the first thread, runtime.rs:47); run with `-- --test-threads=1`.

use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};
use proptest::prelude::*;

use openapp_test_worker::on_main;

/// A single derived node's recipe: an affine combination of prior-layer
/// node *indices* with per-term coefficients plus a constant bias.
#[derive(Clone, Debug)]
struct NodeRecipe {
    /// `(prior_index, coefficient)` terms. `prior_index` indexes into the
    /// flat list of all nodes in strictly-earlier layers (sources are the
    /// first `n_sources` entries).
    terms: Vec<(usize, i64)>,
    bias: i64,
}

/// A full DAG plan: number of sources, then a per-layer list of recipes.
#[derive(Clone, Debug)]
struct DagPlan {
    n_sources: usize,
    layers: Vec<Vec<NodeRecipe>>,
}

/// Proptest strategy for a layered DAG. Each derived node draws 1..=3 terms
/// referencing *any* strictly-earlier node (sources or earlier derived),
/// small coefficients, and a small bias. Affine + small keeps i64 values
/// well clear of overflow across the bounded write sequence.
fn arb_dag() -> impl Strategy<Value = DagPlan> {
    (1usize..=3, 2usize..=4).prop_flat_map(|(n_sources, n_layers)| {
        // Build the layer sizes first, then recipes that reference any
        // earlier node by flat index.
        proptest::collection::vec(1usize..=3, n_layers).prop_flat_map(move |layer_sizes| {
            // `prior_count` grows as we descend layers.
            let mut strategies: Vec<BoxedStrategy<Vec<NodeRecipe>>> = Vec::new();
            let mut prior_count = n_sources;
            for &size in &layer_sizes {
                let cap = prior_count; // nodes available to reference
                let layer_strat = proptest::collection::vec(
                    (
                        proptest::collection::vec((0..cap, -3i64..=3i64), 1..=3),
                        -5i64..=5i64,
                    )
                        .prop_map(|(terms, bias)| NodeRecipe { terms, bias }),
                    size,
                )
                .boxed();
                strategies.push(layer_strat);
                prior_count += size;
            }
            (Just(n_sources), strategies)
                .prop_map(|(n_sources, layers)| DagPlan { n_sources, layers })
        })
    })
}

/// Pure reference: evaluate every node's value from the current source
/// values, in flat-node order (sources first, then layers top-to-bottom).
/// Returns the full flat value vector. NO graph access — this is the
/// ground truth the runtime must match.
fn reference_eval(plan: &DagPlan, sources: &[i64]) -> Vec<i64> {
    let mut vals: Vec<i64> = sources.to_vec();
    for layer in &plan.layers {
        for recipe in layer {
            let mut v = recipe.bias;
            for &(idx, k) in &recipe.terms {
                v += k * vals[idx];
            }
            vals.push(v);
        }
    }
    vals
}

/// Build the live DAG, apply each write to a (round-robin) source, flush,
/// and after EVERY flush compare each derived's real `.peek()` value to the
/// pure reference. Returns the list of (node_index, observed, expected)
/// mismatches (empty == all matched).
fn run_dag_trial(plan: &DagPlan, writes: &[i64]) -> Vec<(usize, i64, i64)> {
    let scope = SignalScope::new();
    scope.run(|| {
        // Allocate sources.
        let sources: Vec<Signal<i64>> = (0..plan.n_sources).map(|_| Signal::new(0_i64)).collect();

        // Allocate derived nodes layer by layer. We keep a flat Vec of
        // readable handles: a closure that `.get()`s the node's value.
        // Derived closures capture earlier handles by Copy.
        let mut node_signals: Vec<ReadSignal<i64>> =
            sources.iter().map(Signal::read_only).collect();
        for layer in &plan.layers {
            let mut layer_signals: Vec<ReadSignal<i64>> = Vec::with_capacity(layer.len());
            for recipe in layer {
                let recipe = recipe.clone();
                let upstream = node_signals.clone();
                let d = derived(move || {
                    let mut v = recipe.bias;
                    for &(idx, k) in &recipe.terms {
                        v += k * upstream[idx].get();
                    }
                    v
                });
                layer_signals.push(d);
            }
            node_signals.extend(layer_signals);
        }

        // Apply writes round-robin across the sources; flush after each;
        // verify the whole DAG against the pure reference each time.
        let mut current_sources = vec![0_i64; plan.n_sources];
        let mut mismatches: Vec<(usize, i64, i64)> = Vec::new();
        for (i, &w) in writes.iter().enumerate() {
            let target = i % plan.n_sources;
            current_sources[target] = w;
            sources[target].set(w);
            SignalRuntime::flush();

            let expected = reference_eval(plan, &current_sources);
            // Check only the derived nodes (indices >= n_sources); sources
            // are trivially equal but checking them is harmless.
            for (node_idx, sig) in node_signals.iter().enumerate() {
                let observed = sig.peek();
                if observed != expected[node_idx] {
                    mismatches.push((node_idx, observed, expected[node_idx]));
                }
            }
        }
        mismatches
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        ..ProptestConfig::default()
    })]

    #[test]
    fn derived_equals_pure_recompute_over_random_layered_dag(
        plan in arb_dag(),
        writes in proptest::collection::vec(-20_i64..=20, 1..16),
    ) {
        let mismatches = on_main(move || run_dag_trial(&plan, &writes));
        prop_assert!(
            mismatches.is_empty(),
            "after flush, every derived must equal its pure affine \
             recompute over current sources; mismatches \
             (node_idx, observed, expected): {:?}",
            mismatches
        );
    }
}
