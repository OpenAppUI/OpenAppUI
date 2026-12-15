//! Witness — `Selection`'s **read** path must not scale with the selected key, so
//! a per-frame `selection.iter()` stays cheap against any model size.
//!
//! This is a distinct axis from the allocation footprint pinned in
//! `redx_advmodel_selection_alloc_footprint.rs`: that one is memory at click
//! time, this one is the work of every read. The branch measured the positional
//! `BitSet` store this witness was written against: `iter()` walked every word
//! up to the highest index and `is_empty()` was a full popcount, so one selected
//! row at index 1e8 cost ~151 ms per read (~6 fps for a view that reads the
//! selection once per frame — against `docs/MODEL_VIEW.md` §1 goal 2, "a
//! `ListModel` over 10M rows is the same shape as one over 10 rows").
//!
//! Sniff's `Selection<K>` is keyed (`IndexSet<K>`), so the witness pins the
//! invariant as WORK, not wall-clock (`conf_perf_witnesses_pin_work`): a probe
//! key counts every hash / equality / clone the selection performs, and
//! reading a one-row selection must do the SAME work whether the row's key is 1
//! or 99_999_999, visiting exactly the one selected key.

use std::cell::Cell;
use std::hash::{Hash, Hasher};

use openapp_model::{Selection, SelectionMode};

thread_local! {
    /// Every hash, equality test and clone a probe key undergoes.
    static KEY_WORK: Cell<u64> = const { Cell::new(0) };
}

fn work() -> u64 {
    KEY_WORK.with(Cell::get)
}

fn tick() {
    KEY_WORK.with(|w| w.set(w.get() + 1));
}

/// A row key that counts the work done on it.
#[derive(Debug)]
struct Probe(u64);

impl Clone for Probe {
    fn clone(&self) -> Self {
        tick();
        Probe(self.0)
    }
}

impl PartialEq for Probe {
    fn eq(&self, other: &Self) -> bool {
        tick();
        self.0 == other.0
    }
}

impl Eq for Probe {}

impl Hash for Probe {
    fn hash<H: Hasher>(&self, state: &mut H) {
        tick();
        self.0.hash(state);
    }
}

/// The work of one frame's reads of a one-row selection holding `row`, and the
/// keys `iter()` visited.
fn read_work(row: u64) -> (u64, Vec<u64>, bool) {
    let mut sel: Selection<Probe> = Selection::new(SelectionMode::Multiple);
    sel.click(Probe(row));
    assert_eq!(sel.len(), 1, "exactly one row is selected");
    let before = work();
    let visited: Vec<u64> = sel.iter().map(|k| k.0).collect();
    let empty = sel.is_empty();
    (work() - before, visited, empty)
}

/// Reading a single-row selection must not cost work proportional to the
/// selected row's key.
#[test]
fn reading_a_one_row_selection_must_not_scale_with_the_row_index() {
    let (low_work, low_visited, low_empty) = read_work(1);
    // The last row of a `RangeModel::new(0..100_000_000)` — a shape the crate
    // documents as legal and cheap.
    let (high_work, high_visited, high_empty) = read_work(99_999_999);

    assert_eq!(low_visited, vec![1], "iter yields the one selected row");
    assert_eq!(
        high_visited,
        vec![99_999_999],
        "iter yields the one selected row"
    );
    assert!(
        !low_empty && !high_empty,
        "a one-row selection is not empty"
    );
    assert_eq!(
        high_work, low_work,
        "reading a ONE-row selection did {high_work} key operations at row 99_999_999 \
         but {low_work} at row 1 — the read path scales with the selected key, so a \
         view that reads the selection once per frame slows down with the model's \
         size (docs/MODEL_VIEW.md §1 goal 2)"
    );
}
