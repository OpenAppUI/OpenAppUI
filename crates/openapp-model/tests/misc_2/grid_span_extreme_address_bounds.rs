//! phase7.7 GR1 capstone — span/merge arithmetic is total over the FULL `u32`
//! address space, plus behavioral depth arms for the span + version tiers.
//!
//! `(u32::MAX, u32::MAX)` is a VALID [`CellAddr`], so recording and querying a
//! merged span that touches the last `u32` line must never overflow the
//! `anchor + extent` arithmetic (`Span::covers` / `Span::last` / the merge
//! extent computation / the structure-op span-adjust loops). A full-axis rect
//! (2³² lines — one more than `u32` holds) is rejected as
//! [`MergeError::InvalidRect`], never a debug panic / release wrap.
//!
//! AP#18 revert-replay: reverting the subtraction-form `Span::covers`, the
//! `anchor + (extent - 1)` parenthesization in `Span::last`, the checked merge
//! extent, or the inclusive span-adjust loop ranges re-REDs the four
//! extreme-address arms below (each panics with an add/sub overflow at HEAD⁻).

use openapp_model::{CellAddr, CellRect, MergeError, Span, SparseGridModel};

// ─────────────────── extreme-address totality (the fix's arms) ──────────────────

/// A 1×1 merge at the very corner of the address space records, and `span_at`
/// resolves it — `Span::covers` must not compute `anchor + extent` (overflow).
#[test]
fn corner_merge_records_and_span_at_resolves_it() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    m.merge(CellRect {
        r0: u32::MAX,
        c0: u32::MAX,
        r1: Some(u32::MAX),
        c1: Some(u32::MAX),
    })
    .expect("a 1x1 merge at (u32::MAX, u32::MAX) is a valid span");
    assert_eq!(
        m.span_at(CellAddr::new(u32::MAX, u32::MAX)),
        Some(Span::new(CellAddr::new(u32::MAX, u32::MAX), 1, 1)),
        "span_at must resolve the corner span without overflowing covers()"
    );
    // A neighbor query misses without overflow either.
    assert_eq!(m.span_at(CellAddr::new(u32::MAX - 1, u32::MAX)), None);
}

/// A second, disjoint merge must run the overlap check against the corner span
/// without overflowing `Span::last` (`anchor + extent - 1` in the wrong order).
#[test]
fn overlap_check_against_corner_span_does_not_overflow() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    m.merge(CellRect {
        r0: u32::MAX,
        c0: u32::MAX,
        r1: Some(u32::MAX),
        c1: Some(u32::MAX),
    })
    .unwrap();
    m.merge(CellRect {
        r0: 0,
        c0: 0,
        r1: Some(1),
        c1: Some(1),
    })
    .expect("a disjoint merge must succeed — intersects() must not overflow");
    // And an ACTUAL overlap with the corner span is still rejected.
    assert_eq!(
        m.merge(CellRect {
            r0: u32::MAX - 1,
            c0: u32::MAX - 1,
            r1: Some(u32::MAX),
            c1: Some(u32::MAX),
        }),
        Err(MergeError::Overlap)
    );
}

/// A full-axis rect describes 2³² lines — unrepresentable in a `u32` extent —
/// and is rejected as `InvalidRect` with NO store mutation and NO version bump
/// (the typed-rejection purity rule), never an overflow.
#[test]
fn full_axis_merge_extent_is_rejected_not_overflowed() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    let v0 = m.model_version();
    assert_eq!(
        m.merge(CellRect {
            r0: 0,
            c0: 0,
            r1: Some(u32::MAX),
            c1: Some(0),
        }),
        Err(MergeError::InvalidRect),
        "full-height extent (2^32 rows) must be typed-rejected"
    );
    assert_eq!(
        m.merge(CellRect {
            r0: 5,
            c0: 0,
            r1: Some(5),
            c1: Some(u32::MAX),
        }),
        Err(MergeError::InvalidRect),
        "full-width extent (2^32 cols) must be typed-rejected"
    );
    assert_eq!(
        m.model_version(),
        v0,
        "Err merges must not bump the version"
    );
    assert_eq!(m.span_at(CellAddr::new(0, 0)), None, "nothing recorded");
}

/// A structure op that shifts a corner-touching span TOWARD zero (always
/// representable) must not overflow the span-adjust loop's range end.
#[test]
fn remove_rows_shifts_corner_span_without_overflow() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    m.merge(CellRect {
        r0: u32::MAX,
        c0: 0,
        r1: Some(u32::MAX),
        c1: Some(0),
    })
    .unwrap();
    m.remove_rows(0, 1); // shift everything up by one — lands at u32::MAX - 1
    assert_eq!(
        m.span_at(CellAddr::new(u32::MAX - 1, 0)),
        Some(Span::new(CellAddr::new(u32::MAX - 1, 0), 1, 1)),
        "the corner span must shift up intact (loop range end must not overflow)"
    );
}

// ───────────────────────── behavioral depth arms ─────────────────────────

/// Failed merges and no-op structure ops must not bump the model version.
#[test]
fn err_merge_and_noop_ops_do_not_bump_version() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    m.merge(CellRect {
        r0: 1,
        c0: 1,
        r1: Some(2),
        c1: Some(2),
    })
    .unwrap();
    let v = m.model_version();
    assert_eq!(
        m.merge(CellRect {
            r0: 2,
            c0: 2,
            r1: Some(3),
            c1: Some(3)
        }),
        Err(MergeError::Overlap)
    );
    assert_eq!(
        m.merge(CellRect {
            r0: 9,
            c0: 9,
            r1: Some(8),
            c1: Some(9)
        }),
        Err(MergeError::InvalidRect)
    );
    assert_eq!(m.model_version(), v, "Err paths must not bump");
    m.insert_rows(5, 0);
    m.remove_cols(5, 0);
    m.move_rows(3, 3, 2);
    assert_eq!(m.model_version(), v, "no-op ops must not bump");
}

/// Every successful mutation kind strictly increases the single counter.
#[test]
fn version_strictly_monotone_across_op_kinds() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    let mut last = m.model_version();
    m.set_cell(CellAddr::new(1, 1), ());
    assert!(m.model_version() > last);
    last = m.model_version();
    m.insert_rows(0, 2);
    assert!(m.model_version() > last);
    last = m.model_version();
    m.remove_cols(0, 1);
    assert!(m.model_version() > last);
    last = m.model_version();
    m.move_rows(0, 1, 1);
    assert!(m.model_version() > last);
    last = m.model_version();
    m.merge(CellRect {
        r0: 8,
        c0: 8,
        r1: Some(9),
        c1: Some(9),
    })
    .unwrap();
    assert!(m.model_version() > last);
}

/// A span fully inside a moved band relocates intact; a span wholly outside
/// shifts as a contiguous unit.
#[test]
fn move_rows_relocates_contained_span_and_shifts_outside_span() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    m.merge(CellRect {
        r0: 0,
        c0: 0,
        r1: Some(1),
        c1: Some(0),
    })
    .unwrap();
    m.merge(CellRect {
        r0: 4,
        c0: 3,
        r1: Some(6),
        c1: Some(3),
    })
    .unwrap();
    m.move_rows(0, 5, 2);
    assert_eq!(
        m.span_at(CellAddr::new(5, 0)),
        Some(Span::new(CellAddr::new(5, 0), 2, 1)),
        "span fully inside the moved band must relocate intact"
    );
    assert_eq!(
        m.span_at(CellAddr::new(2, 3)),
        Some(Span::new(CellAddr::new(2, 3), 3, 1)),
        "span outside the band shifts as a contiguous unit"
    );
}

/// A move that extracts a MIDDLE row of a span tears it → invalidated (dropped),
/// never silently corrupted into a wrong bounding box.
#[test]
fn move_rows_extracting_mid_span_row_invalidates_the_span() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    m.merge(CellRect {
        r0: 4,
        c0: 0,
        r1: Some(6),
        c1: Some(0),
    })
    .unwrap();
    m.move_rows(5, 20, 1);
    assert_eq!(
        m.span_at(CellAddr::new(4, 0)),
        None,
        "a move that extracts a middle row must invalidate the span"
    );
}

/// A merge stamps the damage tiers over exactly its extent — neighbors stay at
/// the sparse default.
#[test]
fn merge_damage_stamp_is_extent_bounded() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    m.merge(CellRect {
        r0: 10,
        c0: 10,
        r1: Some(12),
        c1: Some(12),
    })
    .unwrap();
    let v = m.model_version();
    for line in 10..=12u32 {
        assert_eq!(m.row_version(line), v);
        assert_eq!(m.col_version(line), v);
    }
    assert_eq!(m.row_version(9), 0);
    assert_eq!(m.row_version(13), 0);
}

/// `insert_cols` landing inside a span grows it by `len` (the col mirror).
#[test]
fn insert_cols_grows_span_landed_inside() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    m.merge(CellRect {
        r0: 0,
        c0: 2,
        r1: Some(0),
        c1: Some(4),
    })
    .unwrap();
    m.insert_cols(3, 2);
    assert_eq!(
        m.span_at(CellAddr::new(0, 2)),
        Some(Span::new(CellAddr::new(0, 2), 1, 5)),
        "insert inside a span must grow it by len"
    );
}

/// `remove_rows` covering a span's whole block drops it, while occupied cells
/// below re-key up by `len` and the sparse cardinality is preserved.
#[test]
fn remove_rows_drops_covered_span_and_remaps_cells() {
    let m: SparseGridModel<i32> = SparseGridModel::new();
    m.set_cell(CellAddr::new(10, 0), 42);
    m.merge(CellRect {
        r0: 2,
        c0: 0,
        r1: Some(3),
        c1: Some(1),
    })
    .unwrap();
    m.remove_rows(2, 2);
    assert_eq!(m.span_at(CellAddr::new(2, 0)), None, "covered span dropped");
    assert_eq!(
        m.cell(CellAddr::new(8, 0)),
        Some(42),
        "cell shifted up by 2"
    );
    assert_eq!(m.occupied_cell_count(), 1);
}

/// Gap-closing removal keeps two stacked spans distinct and the overlap check
/// sound afterward.
#[test]
fn remove_compression_keeps_spans_disjoint() {
    let m: SparseGridModel<()> = SparseGridModel::new();
    m.merge(CellRect {
        r0: 0,
        c0: 0,
        r1: Some(1),
        c1: Some(1),
    })
    .unwrap();
    m.merge(CellRect {
        r0: 5,
        c0: 0,
        r1: Some(6),
        c1: Some(1),
    })
    .unwrap();
    m.remove_rows(2, 3);
    let a = m.span_at(CellAddr::new(1, 0)).unwrap();
    let b = m.span_at(CellAddr::new(2, 0)).unwrap();
    assert_ne!(a.anchor, b.anchor, "the two spans must remain distinct");
    assert_eq!(b.anchor, CellAddr::new(2, 0));
    assert!(m
        .merge(CellRect {
            r0: 0,
            c0: 5,
            r1: Some(0),
            c1: Some(6)
        })
        .is_ok());
}
