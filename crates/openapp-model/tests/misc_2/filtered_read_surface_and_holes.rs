//! FILTERED read-surface + materialization-hole witnesses — band-aid-immune
//! coverage for the `rebuild_kept` None-skip branch, the un-overridden
//! `is_empty` default, and the `item` `?` OOB early-return at boundary indices.
//!
//! Subsystem: `filtered` (model-testing Stage-B). These pin the read surface
//! (`FilteredListModel::{len, item, is_empty}` + `rebuild_kept`'s `if let
//! Some(item)` skip) that no `VecModel`-backed test reaches.
//!
//! # Observables (AP#15)
//!
//! Each witness asserts ACTUAL stored values / option returns through the real
//! read surface — `len()`, `item(i)`, `is_empty()` — never a bare bool that a
//! stub could hardcode. The `HoleList` fixture (a custom `ListModel` with a
//! real `None` materialization hole) is the only way to drive the `?` /
//! `if let Some` paths the gap cites; `VecModel::item` only returns `None` for
//! genuine OOB, so the in-range-None branch is dead under `VecModel`.

use openapp_model::{FilteredListModel, ListChange, ListModel, VecModel};

// ===========================================================================
// GAP 12 — rebuild_kept: the `if let Some(item)` None-skip branch — an inner
//          model whose item(idx) returns None for an in-range index (a "hole").
// Kills: `if let Some(item)` -> `.unwrap()` (panic on the hole); pushing
//        inner_idx unconditionally (kept includes a None-item index, corrupting
//        len/item consistency).
// ===========================================================================

/// A custom `ListModel<Item = i32>` with a real materialization HOLE: `item`
/// returns `None` for one in-range index, `Some` otherwise. `len()` COUNTS the
/// hole (so the hole is in-range: `hole_idx < len()`). This is the
/// `item: Option` trait contract an async/unmaterialized backing satisfies —
/// legitimate under `MODEL_VIEW.md:36` (any `ListModel` may have holes).
///
/// The fixture owns ONE notifier (never notified: the fixture never mutates;
/// the witnesses read `len`/`item` only).
struct HoleList {
    notifier: openapp_model::Notifier<openapp_model::ListChange>,
    /// `Some(v)` for a materialized row, `None` for the hole.
    cells: Vec<Option<i32>>,
}

impl HoleList {
    fn new(cells: Vec<Option<i32>>) -> Self {
        HoleList {
            notifier: openapp_model::Notifier::new(),
            cells,
        }
    }
    /// Count of materialized (`Some`) rows — the ground-truth passer count for a
    /// true-for-all predicate.
    fn some_count(&self) -> usize {
        self.cells.iter().filter(|c| c.is_some()).count()
    }
}

impl openapp_model::ModelPublisher for HoleList {
    type Change = openapp_model::ListChange;
    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

impl ListModel for HoleList {
    type Item = i32;
    /// `len()` includes the hole: the hole index is strictly less than `len()`,
    /// so the construction sweep `0..len()` actually visits it.
    fn len_untracked(&self) -> usize {
        self.cells.len()
    }
    /// `Some(v)` for a materialized row, `None` for the hole (in-range), `None`
    /// for genuine OOB — exactly the `item: Option` contract.
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.cells.get(index).copied().flatten()
    }
}

#[test]
fn rebuild_kept_skips_a_none_hole_keeping_len_and_item_consistent() {
    // Inner cells [Some(6), None, Some(8), Some(7)] — a hole at index 1.
    // len() == 4 (hole counted). Predicate true-for-all (so membership is purely
    // about materialization, not the predicate value).
    let inner = HoleList::new(vec![Some(6), None, Some(8), Some(7)]);
    let some_count = inner.some_count(); // 3
    let all: fn(&i32) -> bool = |_x| true;
    let f = FilteredListModel::new(inner, all);

    // The hole is SKIPPED, not unwrapped (no panic) and not pushed (the kept map
    // holds only materialized indices). len() == count of Some rows, NOT 4.
    assert_eq!(
        f.len(),
        some_count,
        "rebuild_kept skips the None hole: len() == count of materialized rows (3), not inner.len() (4)"
    );
    assert_eq!(f.len(), 3);

    // Every outer position materializes (no None leaks into the kept map): the
    // sweep is the materialized passers in inner order, [6, 8, 7].
    let sweep: Vec<i32> = (0..f.len()).map(|o| f.item(o).unwrap()).collect();
    assert_eq!(
        sweep,
        vec![6, 8, 7],
        "the kept map holds only materialized indices; the sweep skips the hole"
    );
    // Direct proof no kept entry points at the hole: item(o) is Some for every
    // o in 0..len (the unwrap above already proves it; this pins the boundary).
    assert_eq!(
        f.item(2),
        Some(7),
        "last kept position resolves (no hole index)"
    );
    assert_eq!(
        f.item(3),
        None,
        "item(len) is None — the hole did not inflate len"
    );
}

#[test]
fn rebuild_kept_with_predicate_and_hole_keeps_only_materialized_passers() {
    // Combine the hole with a real predicate: cells [Some(2), None, Some(7),
    // Some(4), Some(9)], predicate > 5. The hole (idx 1) is skipped; among the
    // materialized rows only 7 and 9 pass → kept [7, 9].
    let inner = HoleList::new(vec![Some(2), None, Some(7), Some(4), Some(9)]);
    let gt5: fn(&i32) -> bool = |x| *x > 5;
    let f = FilteredListModel::new(inner, gt5);

    assert_eq!(f.len(), 2, "only materialized passers 7, 9 are kept");
    let sweep: Vec<i32> = (0..f.len()).map(|o| f.item(o).unwrap()).collect();
    assert_eq!(
        sweep,
        vec![7, 9],
        "the hole is skipped AND the predicate is applied to materialized rows only"
    );
}

// ===========================================================================
// GAP 13 — is_empty: the NOT-overridden trait default (len() == 0) over
//          zero-passers-on-non-empty-inner.
// Kills: a hypothetical override wiring is_empty to inner.is_empty() (would
//        return false for zero-passer-over-nonempty).
// ===========================================================================

#[test]
fn is_empty_reflects_kept_len_not_inner_len() {
    // Non-empty inner [1, 2, 3], predicate > 5 → ZERO passers. is_empty() MUST
    // be true (kept is empty) even though inner.len() == 3. An is_empty wired to
    // inner.is_empty() would return false here.
    let inner = VecModel::from(vec![1, 2, 3]);
    let gt5: fn(&i32) -> bool = |x| *x > 5;
    let f = FilteredListModel::new(inner, gt5);
    assert_eq!(f.len(), 0, "zero passers → outer len 0");
    assert!(
        f.is_empty(),
        "is_empty() is true for zero-passers-over-non-empty-inner (delegates to kept len, \
         NOT inner len)"
    );

    // And the converse: a non-empty kept map → is_empty() false.
    let inner2 = VecModel::from(vec![6, 1]);
    let f2 = FilteredListModel::new(inner2, gt5);
    assert_eq!(f2.len(), 1, "one passer (6)");
    assert!(
        !f2.is_empty(),
        "is_empty() is false when the kept map is non-empty"
    );
}

#[test]
fn is_empty_true_for_empty_inner() {
    // Boundary: an empty inner → empty kept → is_empty() true.
    let inner = VecModel::<i32>::default();
    let all: fn(&i32) -> bool = |_x| true;
    let f = FilteredListModel::new(inner, all);
    assert_eq!(f.len(), 0);
    assert!(f.is_empty(), "empty inner → is_empty() true");
}

// ===========================================================================
// GAP 14 — item: the `?` early-return when kept.get(outer) is None, at
//          usize::MAX / far-OOB / empty-kept.
// Kills: `?` -> `.unwrap()` (panic at OOB/usize::MAX); `get(outer)` ->
//        `get(outer % len)` (wrap-around).
// ===========================================================================

#[test]
fn item_returns_none_at_far_oob_indices_without_panic_or_wrap() {
    // kept = [6, 7] (inner [6, 7], > 5 → both pass), len == 2. The first `?`
    // must fire for any outer >= len BEFORE inner.item is ever called.
    let inner = VecModel::from(vec![6, 7]);
    let gt5: fn(&i32) -> bool = |x| *x > 5;
    let f = FilteredListModel::new(inner, gt5);
    assert_eq!(f.len(), 2);

    assert_eq!(f.item(2), None, "item(len) is None");
    assert_eq!(
        f.item(1000),
        None,
        "item(far-OOB) is None — no panic, no wrap (a `% len` wrap would alias to item(0))"
    );
    assert_eq!(
        f.item(usize::MAX),
        None,
        "item(usize::MAX) is None — the `?` short-circuits before inner.item; \
         no arithmetic overflow, no unwrap panic"
    );
    // A `% len` wrap mutant would make item(2) == item(0) == Some(6); pin that
    // the in-range values are NOT what the OOB probes return.
    assert_eq!(f.item(0), Some(6));
    assert_eq!(f.item(1), Some(7));
}

#[test]
fn item_returns_none_on_empty_kept_map_at_zero_and_max() {
    // Empty-kept proxy: inner [1, 2] (non-empty), predicate > 5 → zero passers.
    // item(0) on an empty kept map must be None (the `?` fires; a `% len` wrap
    // would divide-by-zero panic).
    let inner = VecModel::from(vec![1, 2]);
    let gt5: fn(&i32) -> bool = |x| *x > 5;
    let f = FilteredListModel::new(inner, gt5);
    assert_eq!(f.len(), 0, "zero passers → empty kept");

    assert_eq!(
        f.item(0),
        None,
        "item(0) on empty kept is None (the `?` fires)"
    );
    assert_eq!(
        f.item(usize::MAX),
        None,
        "item(usize::MAX) on empty kept is None"
    );
}

/// A non-test sanity import-use so the `ListChange` import (kept for symmetry
/// with the matrix file's seam) does not warn if unused in this file.
#[allow(dead_code)]
fn _list_change_is_imported(_c: &ListChange) {}
