//! BUG-FIX witness — `RangeModel::new(start..end)` with `start > end` must be a
//! well-defined **empty** model, never a panic.
//!
//! ## The defect
//!
//! `RangeModel::len()` computed the span as a **raw** subtraction:
//!
//! ```ignore
//! fn len(&self) -> usize { self.range.end - self.range.start }
//! ```
//!
//! For any inverted range (`start > end`, e.g. `5..2`) that is `2 - 5`, which
//! **underflows** `usize` and panics `attempt to subtract with overflow` in a
//! debug build (and silently wraps to a colossal bogus length in release — even
//! worse, because `item()` then hands out garbage indices and a `full_sweep`
//! would try to materialize ~1.8e19 rows). A `ListModel` must answer `len()` /
//! `item()` for **any** constructed value without panicking; construction does
//! not validate the range, so `len()` carries the obligation.
//!
//! ## Owner-approved fix
//!
//! `len = self.range.end.saturating_sub(self.range.start)` — an inverted range
//! is **empty** (`len() == 0`), exactly matching `std`'s own `Range` semantics
//! (`(5..2).len() == 0`, `(5..2).count() == 0`, the iterator yields nothing).
//! `item(i)` then returns `None` for every `i` because its bounds guard
//! (`index < self.len()`) is `index < 0`, which is never true — so `item` was
//! already correct *conditional on a non-panicking `len()`*; the single fix at
//! the `len()` site repairs both. This witness audits `item`/`compute_item` for
//! the same hazard and pins that they stay consistent.
//!
//! ## Why band-aid-immune (not a bare bool / return-proxy)
//!
//! - The **panic itself** is the observable: [`std::panic::catch_unwind`] around
//!   the *current* `len()` proves it unwinds today (RED) and stops unwinding
//!   after the fix (GREEN) — a real control-flow fact, not a return value a stub
//!   could fake.
//! - Correctness is pinned against the **`std::ops::Range` reference**: the same
//!   inverted/empty/normal ranges are compared to `ExactSizeIterator::len` /
//!   `Iterator::count` on the real `std` range, so a "fix" that returns some
//!   other wrong constant diverges from the trivially-correct oracle.
//! - The **full materialized sweep** (`(0..model.len()).map(|i| model.item(i))`)
//!   is captured and compared to the `std` range collected into a `Vec` — values,
//!   not a boolean. An impl that made `len()` non-panicking but desynced `item()`
//!   (e.g. wrapped `len` instead of saturating it) would render a different,
//!   non-empty sweep and be caught.

// This witness *deliberately* constructs reversed/empty ranges (`5..2`,
// `usize::MAX..1`) as literals — that inverted shape is the exact defect under
// test. clippy's `reversed_empty_ranges` would otherwise flag every one of them
// as a probable typo, so it is allowed crate-wide for this single-purpose file.
#![allow(clippy::reversed_empty_ranges)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_model::{ListModel, RangeModel};

/// A full `item(0)..item(len)` sweep — every position must materialize, so this
/// doubles as a "no out-of-range `None` inside `0..len`" check. Mirrors the
/// shared `common::full_sweep` oracle (kept inline here so this single-purpose
/// bug-fix witness is self-contained and does not depend on the proptest-only
/// `mod common`).
fn full_sweep(model: &RangeModel) -> Vec<usize> {
    (0..model.len())
        .map(|i| {
            model
                .item(i)
                .expect("every position in 0..len() must materialize")
        })
        .collect()
}

/// The trivially-correct reference: what `std`'s own `Range<usize>` does for the
/// exact same endpoints. `std` is the oracle — an inverted range is empty there.
fn std_reference(range: std::ops::Range<usize>) -> (usize, Vec<usize>) {
    let len = range.clone().count();
    let materialized: Vec<usize> = range.collect();
    debug_assert_eq!(len, materialized.len());
    (len, materialized)
}

#[test]
fn inverted_range_is_empty_and_never_panics() {
    // --- RED-then-GREEN core: the inverted range `5..2`. ---
    //
    // (1) The panic observable. We probe the production `len()` *through*
    //     `catch_unwind`. On the buggy `end - start` impl this unwinds (the
    //     subtraction overflows in debug); after the saturating fix it returns
    //     normally. This is the band-aid-immune control-flow fact: a stub
    //     returning a value cannot fake "did not unwind".
    let probe = catch_unwind(AssertUnwindSafe(|| {
        let model = RangeModel::new(5..2);
        model.len()
    }));
    assert!(
        probe.is_ok(),
        "RangeModel::new(5..2).len() must NOT panic — an inverted range is a \
         well-defined empty model (RED: raw `end - start` underflows usize)"
    );

    // (2) It is EMPTY, matching the `std::ops::Range` oracle exactly.
    let model = RangeModel::new(5..2);
    let (ref_len, ref_sweep) = std_reference(5..2);
    assert_eq!(ref_len, 0, "sanity: std's own (5..2) is empty");

    assert_eq!(
        model.len(),
        ref_len,
        "len() of an inverted range must equal std's (5..2).count() == 0"
    );
    assert!(
        model.is_empty(),
        "an inverted range is_empty() (rides on the saturated len())"
    );

    // (3) `item()` audit — the same-hazard guard. Because `len()` is 0, the
    //     `index < len()` guard in `compute_item` rejects every index, so EVERY
    //     query is `None`. Capture actual values across a spread, including the
    //     would-be-in-bounds-if-wrapped indices, so a wrapped-not-saturated
    //     `len()` (which would make these `Some(garbage)`) is caught.
    for i in [0usize, 1, 2, 3, 5, 100, usize::MAX] {
        assert_eq!(
            model.item(i),
            None,
            "item({i}) of an inverted (empty) range must be None — \
             `compute_item`'s `index < len()` guard rejects all indices when len==0"
        );
    }

    // (4) The full materialized sweep equals std's collected range (the empty
    //     Vec) — a value comparison, not a bool. A desynced `item()` would make
    //     this non-empty and diverge.
    assert_eq!(
        full_sweep(&model),
        ref_sweep,
        "the inverted range renders nothing — full sweep equals std's empty Vec"
    );
    assert_eq!(full_sweep(&model), Vec::<usize>::new());
}

#[test]
fn far_inverted_range_does_not_wrap_to_a_huge_bogus_len() {
    // The release-mode failure mode is *worse* than the debug panic: `2 - 5`
    // wraps to `usize::MAX - 2`, a colossal bogus length that would make a view
    // try to render ~1.8e19 rows. Pin a deeply inverted range against std: it is
    // empty, full stop. (`1..usize::MAX` inverted as `usize::MAX..1`: raw
    // subtraction is `1 - usize::MAX`, the maximal underflow.)
    let probe = catch_unwind(AssertUnwindSafe(|| RangeModel::new(usize::MAX..1).len()));
    assert!(probe.is_ok(), "a deeply inverted range must not panic");

    let model = RangeModel::new(usize::MAX..1);
    assert_eq!(
        model.len(),
        0,
        "a deeply inverted range saturates to 0 — never wraps to ~usize::MAX"
    );
    assert!(model.is_empty());
    assert_eq!(
        model.item(0),
        None,
        "no row materializes from an empty range"
    );
    assert_eq!(
        full_sweep(&model),
        Vec::<usize>::new(),
        "nothing renders from a deeply inverted range"
    );
}

#[test]
fn empty_equal_endpoints_range_regression() {
    // `start == end` is the boundary between normal and inverted: it is empty,
    // and `end - start == 0` does NOT underflow, so it never panicked — but the
    // saturating fix must keep it empty (regression guard that the fix did not
    // perturb the equal-endpoints case). Pinned against the std oracle.
    for (s, e) in [
        (0usize, 0usize),
        (5, 5),
        (1_000, 1_000),
        (usize::MAX, usize::MAX),
    ] {
        let model = RangeModel::new(s..e);
        let (ref_len, ref_sweep) = std_reference(s..e);
        assert_eq!(ref_len, 0, "sanity: std's ({s}..{e}) is empty");

        assert_eq!(model.len(), 0, "({s}..{e}) has len 0");
        assert!(model.is_empty(), "({s}..{e}) is_empty()");
        assert_eq!(model.item(0), None, "item(0) of empty ({s}..{e}) is None");
        assert_eq!(
            full_sweep(&model),
            ref_sweep,
            "empty ({s}..{e}) renders nothing"
        );
    }
}

#[test]
fn normal_range_regression_unaffected_by_the_fix() {
    // The forward-range path must be byte-for-byte unchanged by switching to
    // `saturating_sub`: for `start <= end`, `end.saturating_sub(start)` is
    // identical to `end - start` (no saturation occurs). Pin a non-zero-base
    // normal range fully against the std oracle — len, every item, and the whole
    // materialized sweep — so the fix is proven to be a strict superset of the
    // old behavior on the cases that already worked.
    let model = RangeModel::new(100..105);
    let (ref_len, ref_sweep) = std_reference(100..105);

    assert_eq!(ref_len, 5, "sanity: std's (100..105) has 5 elements");
    assert_eq!(model.len(), ref_len, "normal-range len() == end - start");
    assert!(!model.is_empty(), "a normal range is not empty");

    // Every in-bounds value equals `start + index`, captured (not a bool).
    for (idx, &expected) in ref_sweep.iter().enumerate() {
        assert_eq!(
            model.item(idx),
            Some(expected),
            "item({idx}) over 100..105 must equal Some({expected})"
        );
    }
    // Upper bound exclusive.
    assert_eq!(
        model.item(5),
        None,
        "item(len) is None — upper bound exclusive"
    );

    // The full materialized sweep equals std's collected range, value-for-value.
    assert_eq!(
        full_sweep(&model),
        ref_sweep,
        "the normal range renders exactly std's (100..105).collect()"
    );
    assert_eq!(full_sweep(&model), vec![100, 101, 102, 103, 104]);

    // And the forward path still never panics (it never did) — a control-flow
    // regression guard symmetric with the inverted-range probe.
    let probe = catch_unwind(AssertUnwindSafe(|| RangeModel::new(100..105).len()));
    assert!(probe.is_ok(), "the forward path must not panic");
}
