//! W-d (R4) — Glitch-freedom over a RANDOM diamond / multi-path topology.
//!
//! Property (ARCH §4.5:1672; structurally guaranteed by flush running ALL
//! dirty derived to a fixed point, graph.rs:371-417, BEFORE any effect,
//! graph.rs:419-447): a sink downstream of a diamond never observes a TORN
//! intermediate — one branch updated while a sibling is still stale. The
//! existing `harden_..._diamond_no_torn_intermediate_value.rs` pins this
//! for the fixed shape B=a+1, C=a*2; this widens to a proptest-generated
//! diamond: a random number of parallel branches (2..=6), each an affine
//! map `kᵢ·root + bᵢ` of the single root, with the sink summing them.
//!
//! Glitch detection: for a given root value `r`, the ONLY non-torn sink
//! value is `Σ kᵢ·r + Σ bᵢ`. A torn read would mix `branchᵢ` evaluated at
//! the new `r` with `branchⱼ` still at the old `r` — producing a value
//! NOT in the set `{ sink(r_prev), sink(r_new) }`. We log every sink value
//! the effect observes and assert each is a genuine non-torn image for
//! SOME root value the program actually wrote.
//!
//! Band-aid immunity (AP#15): the observable is an ordered
//! `Rc<RefCell<Vec<i64>>>` of real sink values the effect read; we assert
//! each ∈ the pure non-torn image set (computed in-test, no graph access).
//! A torn intermediate yields a value outside that set and fails. We also
//! assert the per-single-write fire count is exact (init clear + one fire
//! per root-changing write) so a "never recomputes" bug can't pass by
//! logging nothing.
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, ReadSignal, Signal, SignalRuntime, SignalScope};
use proptest::prelude::*;

use openapp_test_worker::on_main;

/// Per-branch affine coefficients: `value = k * root + b`.
#[derive(Clone, Debug)]
struct Branch {
    k: i64,
    b: i64,
}

/// Pure non-torn sink value for a given root: sum of all branch images.
fn pure_sink(branches: &[Branch], root: i64) -> i64 {
    branches.iter().map(|br| br.k * root + br.b).sum()
}

/// Build the random diamond, drive it with the root-write sequence (flush
/// per write), and return the ordered log of sink values the effect read
/// PLUS the exact fire count and the expected fire count (one per
/// root-CHANGING write — the sink is `derived`, so its memo suppresses a
/// no-op recompute).
fn run_topology_trial(branches: &[Branch], roots: &[i64]) -> (Vec<i64>, u64, u64) {
    let scope = SignalScope::new();
    scope.run(|| {
        let root = Signal::new(0_i64);

        // Parallel branches, each a derived affine map of the root.
        let branch_sigs: Vec<ReadSignal<i64>> = branches
            .iter()
            .map({
                let root = root.clone();
                move |br| {
                    let br = br.clone();
                    derived({
                        let root = root.clone();
                        move || br.k * root.get() + br.b
                    })
                }
            })
            .collect();

        // Sink = sum of all branches (reads EVERY branch → the diamond
        // reconvergence point where a torn read would surface).
        let branch_for_sink = branch_sigs.clone();
        let sink = derived(move || branch_for_sink.iter().map(|s| s.get()).sum::<i64>());

        let log: Rc<RefCell<Vec<i64>>> = Rc::new(RefCell::new(Vec::new()));
        let fires = Rc::new(std::cell::Cell::new(0_u64));
        let log_eff = Rc::clone(&log);
        let fires_eff = Rc::clone(&fires);
        let _eff = guarded_effect(move || {
            let v = sink.get();
            log_eff.borrow_mut().push(v);
            fires_eff.set(fires_eff.get() + 1);
        });

        // Drop the registration-run push + count.
        log.borrow_mut().clear();
        fires.set(0);

        let mut last = root.peek();
        let mut expected_fires: u64 = 0;
        for &r in roots {
            root.set(r);
            SignalRuntime::flush();
            // Sink value changes iff root changed (each branch k may be 0,
            // but the SUM over a fixed branch set changes monotonically
            // with root only if Σk != 0; to keep the count exact regardless
            // of Σk we compare the actual pure sink values).
            if pure_sink(branches, r) != pure_sink(branches, last) {
                expected_fires += 1;
            }
            last = r;
        }

        let snapshot = log.borrow().clone();
        (snapshot, fires.get(), expected_fires)
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        ..ProptestConfig::default()
    })]

    #[test]
    fn diamond_sink_is_never_torn_over_random_topology(
        branches in proptest::collection::vec(
            (-4i64..=4, -6i64..=6).prop_map(|(k, b)| Branch { k, b }),
            2..=6,
        ),
        roots in proptest::collection::vec(-15_i64..=15, 1..16),
    ) {
        let br = branches.clone();
        let rs = roots.clone();
        let (observed, fires, expected_fires) =
            on_main(move || run_topology_trial(&br, &rs));

        // The set of all non-torn sink images for the root values the
        // program touched (initial 0 plus every written root).
        let mut valid: HashSet<i64> = HashSet::new();
        valid.insert(pure_sink(&branches, 0));
        for &r in &roots {
            valid.insert(pure_sink(&branches, r));
        }

        // Every observed sink value must be a genuine non-torn image — no
        // value mixing one branch at the new root with a sibling at the old.
        for &v in &observed {
            prop_assert!(
                valid.contains(&v),
                "sink observed a TORN value {} not in the non-torn image \
                 set {:?} (branches: {:?}, roots: {:?})",
                v,
                valid,
                branches,
                roots
            );
        }

        // Exact fire count: one per root-changing write (sink is a derived
        // → its memo suppresses no-op recomputes). Guards against a
        // "never recomputes" bug passing by logging nothing.
        prop_assert_eq!(
            fires,
            expected_fires,
            "sink effect fired {} times; expected one per sink-value-changing \
             write = {} (branches: {:?}, roots: {:?})",
            fires,
            expected_fires,
            branches,
            roots
        );
    }
}
