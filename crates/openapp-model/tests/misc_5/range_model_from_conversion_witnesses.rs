//! GAP — `impl From<Range<usize>> for RangeModel` (`range_model.rs:144-150`) is
//! NEVER exercised anywhere in the crate.
//!
//! ## The gap
//!
//! Every existing `RangeModel` test constructs via [`RangeModel::new`]. No test
//! anywhere calls `RangeModel::from(r)`, `r.into()`, or
//! `let m: RangeModel = (a..b).into()`. The `From` body
//! (`RangeModel::new(range)`) is entirely uncovered, so a mutant that stubs the
//! conversion (e.g. `from(_) -> RangeModel::new(0..0)` /
//! `Default::default()`-style, or swaps `range` for an empty/inverted range, or
//! deletes the impl in a refactor) is invisible — every other test still passes.
//!
//! ## Why band-aid-immune (not a bare bool / return-proxy)
//!
//! The witness constructs **through the conversion** and then captures the
//! model's ACTUAL STORED endpoints behaviorally — via `len()` / `item(i)` values
//! and a full materialized sweep — never a `bool` a stub could return. Crucially
//! it also pins an **oracle equivalence**: `RangeModel::from(a..b)` must answer
//! identically to `RangeModel::new(a..b)` for a spread of indices, so a
//! conversion that produces a *different* (wrong-bounds) model than `new` is
//! caught even though both are "some RangeModel".

use std::ops::Range;

use openapp_model::{ListModel, RangeModel};

/// A full `item(0)..item(len)` sweep — captured values, the canonical
/// "what does this model render" observable (kept inline so this witness is
/// self-contained and does not pull in the proptest-only `mod common`).
fn full_sweep(model: &RangeModel) -> Vec<usize> {
    (0..model.len())
        .map(|i| {
            model
                .item(i)
                .expect("every position in 0..len() must materialize")
        })
        .collect()
}

#[test]
fn from_range_conversion_stores_the_real_endpoints() {
    // --- Construct via the trait method `RangeModel::from`, capture STORED
    //     state through behavior (not a bool). ---
    let m = RangeModel::from(100..105);

    assert_eq!(m.len(), 5, "from(100..105) must store a 5-wide span");
    assert!(!m.is_empty(), "from(100..105) is non-empty");

    // The base endpoint is stored, not dropped: item(0) == start, not 0.
    assert_eq!(
        m.item(0),
        Some(100),
        "from(100..105).item(0) must be Some(100) == stored start — \
         a stub that forgot `start` (e.g. new(0..n)) would give Some(0)"
    );
    assert_eq!(
        m.item(4),
        Some(104),
        "from(100..105).item(4) must be Some(104) == start + 4"
    );
    // Upper bound exclusive — proves the END endpoint is stored, not widened.
    assert_eq!(
        m.item(5),
        None,
        "from(100..105).item(5) is None — stored end is exclusive"
    );

    // The whole rendered view, value-for-value — a stub returning a different
    // (e.g. 0-based or empty) model diverges here.
    assert_eq!(
        full_sweep(&m),
        vec![100, 101, 102, 103, 104],
        "from(100..105) renders exactly start..end"
    );
}

#[test]
fn into_conversion_via_type_ascription_drives_the_same_from_body() {
    // The `.into()` spelling routes through the SAME `From` body via the blanket
    // `Into` impl. Pin it through type ascription so the conversion target is
    // unambiguous, and capture stored state.
    let m: RangeModel = (7..7).into();
    assert!(
        m.is_empty(),
        "(7..7).into() is an empty model — the conversion stored the empty span, \
         not some non-empty default"
    );
    assert_eq!(m.len(), 0, "(7..7).into() has len 0");
    assert_eq!(
        m.item(0),
        None,
        "an empty converted range materializes nothing"
    );
    assert_eq!(full_sweep(&m), Vec::<usize>::new());

    // A non-empty, non-zero base via `.into()` — value capture proves `start`
    // survived the conversion.
    let based: RangeModel = (1_000..1_003).into();
    assert_eq!(based.len(), 3);
    assert_eq!(
        full_sweep(&based),
        vec![1_000, 1_001, 1_002],
        "(1_000..1_003).into() renders start..end through the From body"
    );
}

#[test]
fn from_is_an_exact_oracle_equivalent_of_new() {
    // The DEFINING contract of the `From` impl (its body is literally
    // `RangeModel::new(range)`): `RangeModel::from(r)` must answer IDENTICALLY to
    // `RangeModel::new(r)` for every index. This is the band-aid-immune oracle —
    // `new` is the trivially-correct reference; a conversion that diverges from
    // it (swapped/empty/inverted range, dropped endpoint) is caught even though
    // both sides are "a RangeModel".
    //
    // Cover a spread of range shapes, including a non-zero base (so value !=
    // index and a start-dropping stub is exposed) and an empty one.
    let cases: [Range<usize>; 5] = [
        0..0,       // empty at origin
        0..10,      // 0-based, value == index
        100..105,   // non-zero base, value != index
        42..43,     // single element (the off-by-one boundary)
        500..1_000, // wider non-zero base
    ];

    for r in cases {
        let via_from = RangeModel::from(r.clone());
        let via_new = RangeModel::new(r.clone());

        // len() oracle equivalence.
        assert_eq!(
            via_from.len(),
            via_new.len(),
            "from({r:?}).len() must equal new({r:?}).len()"
        );
        assert_eq!(
            via_from.is_empty(),
            via_new.is_empty(),
            "from({r:?}).is_empty() must equal new({r:?}).is_empty()"
        );

        // item() oracle equivalence over a spread spanning the in-range and the
        // first out-of-range index (len, and len+1) — pins both the bounds guard
        // and the start-arithmetic against the `new` reference.
        let len = via_new.len();
        let probe_indices = [0usize, len.saturating_sub(1), len, len + 1, len + 100];
        for i in probe_indices {
            assert_eq!(
                via_from.item(i),
                via_new.item(i),
                "from({r:?}).item({i}) must equal new({r:?}).item({i}) — \
                 the From body is exactly RangeModel::new(range)"
            );
        }

        // Full materialized sweep equivalence — the strongest value-level check.
        assert_eq!(
            full_sweep(&via_from),
            full_sweep(&via_new),
            "from({r:?}) and new({r:?}) must render identical views"
        );
    }
}
