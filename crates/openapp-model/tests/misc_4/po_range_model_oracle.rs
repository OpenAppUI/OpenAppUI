//! PROPERTY-ORACLE — `RangeModel` differential + zero-materialization suites.
//!
//! Subsystem: `property-oracle` (model-testing Stage-B). Covers the
//! property-oracle gap entries:
//!
//!   * **#5 — DIFFERENTIAL ORACLE:** `RangeModel == (start..end)` for any
//!     `start <= end`, plus the inverted-range totality edge (`start > end`
//!     must not panic and `len() == 0`).
//!   * **#20 — ZERO-MATERIALIZATION across astronomical ranges:** construction
//!     allocates nothing and `item()` computes exactly one value per call,
//!     regardless of range size — proven via the `#[doc(hidden)]`
//!     `item_with_spy` compute-counter (`compute_count` bumps once per in-range
//!     query, zero for out-of-range), generalized over random indices and
//!     widths up to `~10^18`.
//!
//! Band-aid-immune observables — never a bare bool / return value:
//!   * the differential equality compares the FULL `item()` sweep against the
//!     independently-computed std `(start..end).collect()` oracle;
//!   * the zero-materialization suite reads the *production* compute counter
//!     (`item_with_spy`), which is fused to the single arithmetic compute site —
//!     a bulk-fill impl trips it to the range size; an eager `collect()` in
//!     `new` would have to allocate `10^18` elements (OOM) to answer.
//!
//! Production untouched: this file only drives the existing `RangeModel` public
//! + `#[doc(hidden)]` __test-support surface.

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;

use openapp_model::{ListModel, RangeModel};
use proptest::prelude::*;

proptest! {
    // =======================================================================
    // #5 — DIFFERENTIAL ORACLE: RangeModel == the std (start..end).
    // For any valid range, the full sweep equals `(start..end).collect()`, and
    // out-of-range / usize::MAX index reads are `None`.
    // =======================================================================

    /// A valid `start..end` (start <= end) renders exactly the std range.
    ///
    /// `end` is bounded so the eager oracle `(start..end).collect()` stays
    /// affordable; the SEPARATE astronomical-width suite (#20) drives the
    /// zero-materialization edge via the spy without ever materializing.
    #[test]
    fn differential_range_equals_std(start in 0usize..5_000, width in 0usize..5_000) {
        let end = start + width;
        let model = RangeModel::new(start..end);

        // Oracle: the trivially-correct std range, materialized.
        let oracle: Vec<usize> = (start..end).collect();

        // len() mirrors the std range length.
        prop_assert_eq!(model.len(), oracle.len());

        // The full sweep equals the oracle element-for-element.
        let sweep: Vec<usize> = (0..model.len()).map(|i| model.item(i).unwrap()).collect();
        prop_assert_eq!(sweep, oracle);

        // item(start_offset i) == start + i for every valid i (pinned directly,
        // not just via the sweep — catches a `start`-independent off-by-base).
        for i in 0..width.min(64) {
            prop_assert_eq!(model.item(i), Some(start + i));
        }

        // Out-of-range and usize::MAX are None (totality, no panic).
        prop_assert_eq!(model.item(width), None);
        prop_assert_eq!(model.item(width + 1), None);
        prop_assert_eq!(model.item(usize::MAX), None);
    }

    /// INVERTED-RANGE totality edge: `start > end` must NOT panic; `len()` is 0
    /// (the `saturating_sub` contract), every `item()` is `None`, and
    /// `is_empty()` agrees.
    #[test]
    fn inverted_range_is_empty_and_total(end in 0usize..5_000, extra in 1usize..5_000) {
        let start = end + extra; // start > end -> inverted
        let model = RangeModel::new(start..end);

        // saturating_sub => 0, never a panic / underflow.
        prop_assert_eq!(model.len(), 0);
        prop_assert!(model.is_empty());

        // Every probe — including 0, a mid value, and usize::MAX — is None.
        prop_assert_eq!(model.item(0), None);
        prop_assert_eq!(model.item(end), None);
        prop_assert_eq!(model.item(start), None);
        prop_assert_eq!(model.item(usize::MAX), None);
    }

    // =======================================================================
    // #20 — ZERO-MATERIALIZATION across astronomical ranges.
    // Construction over a 10^18-wide range returns immediately (it cannot have
    // materialized — that would OOM), and `item_with_spy` bumps the compute
    // counter exactly once per in-range query and zero times for out-of-range.
    // =======================================================================

    /// Over an ASTRONOMICAL range (width up to ~10^18), K random in-range
    /// `item_with_spy` calls bump the production compute counter EXACTLY K
    /// times, and J out-of-range calls bump it ZERO additional times.
    ///
    /// Band-aid-immune: the counter is fused to the single arithmetic compute
    /// site inside `compute_item`. A bulk-producing `item()` would route every
    /// produced value through the counted path (tripping the counter to the
    /// range size); an eager `(0..n).collect()` in `new` would OOM on a 10^18
    /// width before this test could read the counter at all. The post-bounds
    /// placement of the bump is pinned by the out-of-range J-calls staying at 0.
    #[test]
    fn zero_materialization_spy_counts_exactly_one_per_in_range_call(
        start in 0u64..1_000_000_000,
        // width up to ~10^18 — far beyond any allocation budget.
        width in 1u64..1_000_000_000_000_000_000,
        // up to 32 random in-range probes + 8 out-of-range probes.
        in_offsets in proptest::collection::vec(0.0f64..1.0, 0..32),
        oob_extra in proptest::collection::vec(1usize..1_000, 0..8),
    ) {
        let start = start as usize;
        let width = width as usize;
        let model = RangeModel::new(start..start + width);

        // Construction did not materialize: len() is the pure subtraction.
        prop_assert_eq!(model.len(), width);

        let spy = Cell::new(0usize);

        // K in-range probes, each resolved to a valid index in 0..width. After
        // the n-th probe (1-based) the counter must read exactly n.
        for (n, frac) in in_offsets.iter().enumerate() {
            let idx = ((frac * width as f64) as usize).min(width - 1);
            let got = model.item_with_spy(idx, &spy);
            prop_assert_eq!(got, Some(start + idx), "in-range value must be start+idx");
            // The counter bumped exactly once for THIS produced value.
            prop_assert_eq!(spy.get(), n + 1, "exactly one compute per in-range item call");
        }

        // J out-of-range probes: each is None and bumps the counter ZERO times
        // (the bump sits AFTER the bounds guard).
        let before_oob = spy.get();
        for extra in &oob_extra {
            // width + extra is unconditionally out of range.
            let got = model.item_with_spy(width + extra, &spy);
            prop_assert_eq!(got, None, "out-of-range query is None");
        }
        prop_assert_eq!(spy.get(), before_oob, "out-of-range queries must not bump the compute counter");

        // usize::MAX is also out of range and does not bump / panic.
        let got = model.item_with_spy(usize::MAX, &spy);
        prop_assert_eq!(got, None);
        prop_assert_eq!(spy.get(), before_oob);
    }
}
