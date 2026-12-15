//! ══════════════════════════════════════════════════════════════════════════
//! `SparseGridModel::occupied_bounds` — direct model-tier contract witness.
//!
//! The accessor shipped with G2 (per-piece disjoint TSV, 822ad1a4d) where it
//! was covered only TRANSITIVELY through the widget-tier whole-axis-clip
//! witness. The G2 verifier called out the gap: a NEW public model API takes a
//! direct model-crate test (house rule — public surface is hardened and pinned
//! where it lives, not where it happens to be consumed). These arms pin the
//! rustdoc contract at `crates/openapp-model/src/grid.rs::occupied_bounds`:
//!
//!   1. an empty model returns `None` (never a zeroed rect);
//!   2. a single cell yields the degenerate rect (its own addr, both corners);
//!   3. the bound is the min/max FOLD over live keys — corners contributed by
//!      DIFFERENT cells, interior cells irrelevant, insertion order irrelevant;
//!   4. an explicitly `set_cell`'d [`CellContent::Empty`] COUNTS as occupied —
//!      the bound is over STORAGE, not non-empty content.
//!
//! The O(occupied)-not-address-space property is structural (a fold over
//! `HashMap` keys) and already pinned behaviorally by the widget-tier clip
//! witness driving a `usize::MAX` whole-axis selection; it is not re-pinned
//! here.
//! ══════════════════════════════════════════════════════════════════════════

use openapp_model::{CellAddr, CellContent, CellRect, CellValue, SparseGridModel};

fn int(v: i64) -> CellContent {
    CellContent::Value(CellValue::Int(v))
}

#[test]
fn empty_model_has_no_occupied_bounds() {
    let model: SparseGridModel<CellContent> = SparseGridModel::new();
    assert_eq!(
        model.occupied_bounds(),
        None,
        "an empty model must report None — a zeroed CellRect would claim cell \
         (0,0) is occupied"
    );
}

#[test]
fn single_cell_is_a_degenerate_rect_at_its_own_addr() {
    let model = SparseGridModel::new();
    model.set_cell(CellAddr::new(7, 3), int(1));
    assert_eq!(
        model.occupied_bounds(),
        Some(CellRect {
            r0: 7,
            c0: 3,
            r1: Some(7),
            c1: Some(3)
        }),
        "one stored cell bounds itself: both corners at (7,3)"
    );
}

#[test]
fn bounds_fold_min_max_across_scattered_cells() {
    let model = SparseGridModel::new();
    // No single cell sits at either corner of the answer: the min row and min
    // col come from DIFFERENT cells (as do the maxes), so any implementation
    // that tracks a "first"/"last" cell instead of folding per-axis fails.
    // Insertion order is deliberately shuffled.
    model.set_cell(CellAddr::new(50, 8), int(1)); // max row
    model.set_cell(CellAddr::new(12, 2), int(2)); // min col
    model.set_cell(CellAddr::new(9, 40), int(3)); // min row, max col
    model.set_cell(CellAddr::new(20, 20), int(4)); // interior — must not matter
    assert_eq!(
        model.occupied_bounds(),
        Some(CellRect {
            r0: 9,
            c0: 2,
            r1: Some(50),
            c1: Some(40)
        }),
        "the bound is the per-axis min/max fold over ALL live keys, with \
         corners assembled from different cells"
    );
}

#[test]
fn explicitly_set_empty_counts_as_occupied() {
    let model = SparseGridModel::new();
    model.set_cell(CellAddr::new(1, 1), int(5));
    model.set_cell(CellAddr::new(30, 6), CellContent::Empty);
    assert_eq!(
        model.occupied_bounds(),
        Some(CellRect {
            r0: 1,
            c0: 1,
            r1: Some(30),
            c1: Some(6)
        }),
        "a set_cell'd Empty holds a store entry and widens the bound — the \
         contract is over STORAGE, not non-empty content (rustdoc: 'the bound \
         is over storage')"
    );
}
