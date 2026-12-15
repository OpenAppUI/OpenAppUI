//! W-40.2 WITNESS — equal sort keys preserve **insertion order** in a
//! `SortedListModel`: rows with the same key render in the order they were
//! pushed (the QSortFilterProxyModel stable-sort guarantee).
//! Card: p5m-40 (docs/build/phase5.0-Model/p5m-40-sorted-list-model.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5 (W-40.2).
//!
//! # Band-aid-immune observable (AP#15) — the REAL rendered `item()` sequence
//!
//! The inner item type carries a **sort key + a distinct insertion tag** so
//! equal keys are distinguishable: `Tagged { key, tag }`. The comparator
//! compares **only the key** — the tag is invisible to the sort, so all rows
//! with the same key are genuinely "equal" to the comparator. The witness pushes
//! equal-key rows in a known tag order (interleaved with distinct keys), then
//! **sweeps the proxy's `item()` from `0..len()`** and reads the actual rendered
//! `Tagged` sequence — a value capture through the real indirection, NOT a bool.
//!
//! The assertion: within the equal-key run the **tags appear in insertion
//! order** (`[0, 1, 2]`), and the smaller-key rows sort before / the larger-key
//! rows after.
//!
//! # Wrong-fixes this catches (card §4 is_red matrix)
//!
//!   - **Naive `binary_search_by` landing anywhere in the equal run** (no
//!     tie-break): the three equal-key tags render in an arbitrary / interleaved
//!     order (e.g. `[2, 0, 1]`) → RED.
//!   - **DD-40b tie-break** (equal key → treat as `Greater`/continue-right so the
//!     insert lands AFTER the run): tags render `[0, 1, 2]` → GREEN.
//!
//! is_red = true (conceptual) — GREEN against the DD-40b tie-break-by-inner-index
//! (insert after equals), RED under a naive mid-run `binary_search_by`.
//!
//! # Greening mechanism (traced end-to-end to the observable)
//!
//! On each inner `Inserted`, the proxy's `binary_search_by` over the indirection
//! forces an `Equal` sort key to compare as "go right", so `Vec::insert` lands
//! the new row at the **end** of its equal run. Each later-pushed equal-key row
//! therefore sits after the existing equals; the `item()` mapping site renders
//! the indirection order faithfully (it is the only "display order" — there is no
//! separate sort). So the swept sequence preserves insertion order among equal
//! keys.
//!
//! # How the witness fires REAL inner mutations
//!
//! Identical seam to W-40.1: the inner `VecModel<Tagged>` is held behind a shared
//! `SharedVec` handle (`Rc<VecModel<Tagged>>` + a delegating `ListModel` impl);
//! the witness keeps one handle and gives the proxy a `clone()`. Pushing through
//! the witness's handle fires the real inner `Inserted` into the proxy's
//! registered listener — the production incremental-insert path, no test-only
//! hook on `SortedListModel`.

use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{ListModel, SortedListModel, VecModel};

/// The inner item: a sort `key` plus a distinct insertion `tag`. The comparator
/// looks at `key` ONLY, so equal-key rows are genuinely "equal" to the sort and
/// their relative order is determined entirely by the stability tie-break. The
/// `tag` is the witness's probe into where each equal-key row actually landed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tagged {
    key: u32,
    tag: u32,
}

/// A thin shared handle over a `VecModel<Tagged>`: `Rc<VecModel<Tagged>>` with a
/// `ListModel` impl that delegates to the inner model. Cloning yields another
/// handle to the **same** `VecModel`, so a mutation through one handle is
/// observed by a listener registered through another — the seam used to fire
/// real inner `Inserted`s after the proxy has subscribed.
#[derive(Clone)]
struct SharedVec(Rc<VecModel<Tagged>>);

impl SharedVec {
    fn from(items: Vec<Tagged>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
    }
    fn push(&self, value: Tagged) {
        self.0.push(value);
    }
}

impl ListModel for SharedVec {
    type Item = Tagged;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<Tagged> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedVec {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

#[test]
fn equal_keys_render_in_insertion_order() {
    // Start empty so every row arrives through the incremental insert path (the
    // one the tie-break governs) — not the initial `sort_by`.
    let inner = SharedVec::from(Vec::new());
    let driver = inner.clone();

    // Compare on `key` ONLY — the tag is invisible to the comparator, so the
    // three key==5 rows are all mutually "equal" to the sort.
    let by_key = |a: &Tagged, b: &Tagged| -> Ordering { a.key.cmp(&b.key) };

    let sorted: SortedListModel<SharedVec> = SortedListModel::new(inner, by_key);

    // Push, in a KNOWN order, three equal-key rows (key==5, tags 0,1,2)
    // interleaved with distinct keys (a smaller key==1 and a larger key==9). The
    // interleaving forces the proxy to place each equal-key row incrementally via
    // the binary-search-insert path, with other rows already present around the
    // equal run.
    driver.push(Tagged { key: 5, tag: 0 }); // first equal-key row
    driver.push(Tagged { key: 1, tag: 0 }); // sorts BEFORE the key==5 run
    driver.push(Tagged { key: 5, tag: 1 }); // second equal-key row
    driver.push(Tagged { key: 9, tag: 0 }); // sorts AFTER the key==5 run
    driver.push(Tagged { key: 5, tag: 2 }); // third equal-key row

    // Sweep the proxy's rendered order through the real `item()` mapping site —
    // the actual stored values the indirection exposes.
    let rendered: Vec<Tagged> = (0..sorted.len()).map(|o| sorted.item(o).unwrap()).collect();

    // The expected stable order: key==1 first, then the key==5 run in INSERTION
    // (tag) order [0, 1, 2], then key==9.
    let expected = vec![
        Tagged { key: 1, tag: 0 },
        Tagged { key: 5, tag: 0 },
        Tagged { key: 5, tag: 1 },
        Tagged { key: 5, tag: 2 },
        Tagged { key: 9, tag: 0 },
    ];
    assert_eq!(
        rendered, expected,
        "equal keys must render in insertion order (DD-40b stability): the key==5 run \
         is [tag 0, tag 1, tag 2], key==1 before, key==9 after. A naive binary_search_by \
         landing mid-run would interleave the tags."
    );

    // Focused sub-assertion isolating the equal-key run's tag order — the exact
    // observable a naive (non-tie-breaking) insert would scramble.
    let key5_tags: Vec<u32> = rendered
        .iter()
        .filter(|t| t.key == 5)
        .map(|t| t.tag)
        .collect();
    assert_eq!(
        key5_tags,
        vec![0, 1, 2],
        "within the equal-key (key==5) run the tags must appear in insertion order [0,1,2]"
    );

    // And the keys are globally non-decreasing — the sort is correct overall, not
    // just stable within the run.
    let keys: Vec<u32> = rendered.iter().map(|t| t.key).collect();
    assert!(
        keys.windows(2).all(|w| w[0] <= w[1]),
        "the rendered keys are non-decreasing (the view is correctly sorted)"
    );
    assert_eq!(keys, vec![1, 5, 5, 5, 9], "exact rendered key sequence");
}
