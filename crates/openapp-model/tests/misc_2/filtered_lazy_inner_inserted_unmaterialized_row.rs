//! MTCF/filtered — `FilteredListModel`'s inner-`Inserted` handler tolerates a
//! **load-not-ready** inner row: when the inner emits `Inserted { start, len }`
//! but `inner.item(inner_idx)` returns `None` for an inserted index (the
//! documented load-not-ready / out-of-bounds signal, `docs/MODEL_VIEW.md:316`),
//! the row is **skipped** (not tested against the predicate, not added to
//! `kept`) — covering the `if let Some(item) = self.inner.item(inner_idx)`
//! guard's `None` arm in `on_inner_inserted` (`filtered.rs:154`).
//!
//! # Why this is a real, reachable production path (not a band-aid)
//!
//! `FilteredListModel::new` accepts ANY `M: ListModel`. A lazy / paged inner
//! model — one whose `len()` is the logical row count but whose `item(i)` returns
//! `None` for an index whose page has not loaded — is an explicitly documented
//! `ListModel` shape (the load-not-ready signal). Such a model can emit
//! `Inserted` for a logical row before its value materializes. The filter must
//! not panic or mis-index on that row; it skips it (it cannot test an absent
//! value against the predicate). This witness drives exactly that with a minimal
//! lazy inner built on the real p5m-01 `ListSubstrate` notify path.
//!
//! # Band-aid-immune observable
//!
//! The observable is the filtered view's real read surface (`len()` + the
//! `item()` sequence) AFTER the mixed insert: only the rows whose values
//! materialized AND passed the predicate appear; the unmaterialized index is
//! absent, and the proxy did not panic. Never a bare bool.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{FilteredListModel, ListChange, ListModel, Notifier};

/// A lazy inner list: `slots` holds `Option<i32>` — `Some` is a materialized
/// row, `None` is an in-range-but-not-yet-loaded row (the load-not-ready signal).
/// `len()` counts ALL slots (logical length); `item()` returns `None` for an
/// unmaterialized slot. Built on the real `ListSubstrate` so `subscribe`/`notify`
/// drive the genuine production change path into the filter.
struct LazyInner {
    slots: RefCell<Vec<Option<i32>>>,
    notifier: Notifier<ListChange>,
}

#[derive(Clone)]
struct LazyList(Rc<LazyInner>);

impl LazyList {
    fn new() -> Self {
        LazyList(Rc::new(LazyInner {
            slots: RefCell::new(Vec::new()),
            notifier: Notifier::<ListChange>::new(),
        }))
    }

    /// Append `slots_to_add` logical rows at the end (each `Some` or `None`),
    /// then fire ONE real `Inserted { start, len }` covering the whole run — so
    /// the filter's `on_inner_inserted` processes a batch that mixes materialized
    /// and unmaterialized rows in a single change.
    fn insert_run(&self, slots_to_add: &[Option<i32>]) {
        let start = self.0.slots.borrow().len();
        self.0.slots.borrow_mut().extend_from_slice(slots_to_add);
        self.0.notifier.notify(&ListChange::Inserted {
            start,
            len: slots_to_add.len(),
        });
    }
}

impl ListModel for LazyList {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        // Logical length includes unmaterialized (None) slots.
        self.0.slots.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        // `None` for both out-of-range AND in-range-but-unmaterialized indices —
        // the load-not-ready signal.
        self.0.slots.borrow().get(index).copied().flatten()
    }
}

impl openapp_model::ModelPublisher for LazyList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier.clone()
    }
}

/// An inner `Inserted` batch that includes an UNMATERIALIZED (`None`) row drives
/// the `item() == None` skip arm: the unmaterialized index is omitted from the
/// filtered view; the materialized passers appear; no panic.
#[test]
fn inserted_run_with_unmaterialized_row_skips_it_without_panic() {
    let inner = LazyList::new();
    // Keep evens.
    let filtered: FilteredListModel<LazyList, _> =
        FilteredListModel::new(inner.clone(), |x: &i32| x % 2 == 0);

    // Insert a run mixing: materialized-even (2, passes), UNMATERIALIZED (None,
    // load-not-ready → must be skipped at the `item()==None` arm), materialized-
    // odd (3, fails predicate), materialized-even (4, passes).
    inner.insert_run(&[Some(2), None, Some(3), Some(4)]);

    // The filtered view shows exactly the materialized evens, in inner order. The
    // unmaterialized slot is absent (it was skipped before the predicate, so it
    // never entered `kept`); the odd was tested and rejected.
    assert_eq!(
        filtered.len(),
        2,
        "two materialized evens kept; None-row skipped, odd rejected"
    );
    assert_eq!(filtered.item(0), Some(2));
    assert_eq!(filtered.item(1), Some(4));
    assert_eq!(filtered.item(2), None, "no third kept row");

    // A second insert run that is ENTIRELY unmaterialized fires the skip arm for
    // every offset and must emit nothing / keep the view unchanged (DD-41f
    // zero-passer no-emit) — and must not panic.
    inner.insert_run(&[None, None]);
    assert_eq!(
        filtered.len(),
        2,
        "an all-unmaterialized insert run adds nothing"
    );
    assert_eq!(filtered.item(0), Some(2));
    assert_eq!(filtered.item(1), Some(4));
}
