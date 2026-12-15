//! [`VecModel`] — the one-line owned-data [`ListModel`] implementation.
//!
//! `VecModel<T>` wraps a `RefCell<Vec<T>>` in a reactive shell: each of its
//! seven mutators ([`push`](VecModel::push) / [`insert`](VecModel::insert) /
//! [`remove`](VecModel::remove) / [`update`](VecModel::update) /
//! [`move_item`](VecModel::move_item) / [`clear`](VecModel::clear) /
//! [`truncate`](VecModel::truncate)) computes the exact `{start, len}` /
//! `{from, to, len}` from **live state**, mutates the backing `Vec`, then
//! **synchronously emits** the documented [`ListChange`] for that one
//! mutation — inside the call, before returning. One mutation → one change;
//! a `move_item` to the same index, a `clear` of an empty model and a
//! `truncate` to a length at or above the current one emit nothing. Batching a *burst* of
//! mutations into one downstream notification is the job of the
//! [`CoalescingListModel`](crate::CoalescingListModel) proxy (it buffers inner
//! changes and collapses them on `flush`), not of this model.
//!
//! The model owns one `Notifier<ListChange>`: its tracked getters subscribe
//! readers to the notifier's signal channel, `subscribe` registers precise
//! listeners on it, and each mutator publishes through it.
//!
//! [`move_item`](VecModel::move_item) relocates a single row and emits one
//! `Moved { from, to, len: 1 }`, the only change without a `{start, len}`
//! payload; [`clear`](VecModel::clear) and [`truncate`](VecModel::truncate)
//! emit a precise `Removed`. `Reset` is the one [`ListChange`] variant
//! `VecModel` never emits.
//!
//! ```
//! use openapp_model::{ListModel, VecModel};
//!
//! let model = VecModel::from(vec![1, 2, 3]);
//! model.push(4);        // emits ListChange::Inserted { start: 3, len: 1 }
//! model.remove(0);      // emits ListChange::Removed  { start: 0, len: 1 }
//! model.update(2, 99);  // emits ListChange::Updated  { start: 2, len: 1 }
//! model.move_item(0, 2); // emits ListChange::Moved { from: 0, to: 2, len: 1 }
//! assert_eq!(model.len(), 3);
//! ```

use std::cell::RefCell;

use crate::keyed_items::KeyedItems;
use crate::list::{ListChange, ListModel};
use crate::subscription::Notifier;

/// A reactive, `Vec`-backed [`ListModel`] over owned items.
///
/// The canonical "a `Vec` driving a `ListView`" backing: construct with
/// [`VecModel::from`]`(vec![…])` or [`VecModel::default`], then mutate with the
/// seven reactive mutators. Each mutator emits the documented [`ListChange`]
/// **synchronously, inside the call** to every listener registered via
/// [`subscribe`](crate::ModelChannels::subscribe).
///
/// The `ListModel` impl is gated on `T: Clone + 'static` (so [`item`](VecModel::item)
/// can return an owned clone), but the struct,
/// constructors, and mutators are available for any `T` — the trait bound only
/// gates the read surface that must clone.
///
/// # Signal publication and precise changes
///
/// Public reads track this model's publication source in the signal graph.
/// Precise change listeners remain synchronous for model composition; they do
/// not require a graph flush. Notification preserves the existing reentrant
/// queue and bounded-delivery behavior. When nested writes invalidate delta
/// coordinates, later listeners receive `Reset` and rebuild from live data.
///
/// [`Subscription`]: crate::Subscription
pub struct VecModel<T> {
    /// The live backing data. Borrowed mutably by each mutator and immutably by
    /// [`len`](VecModel::len) / [`item`](VecModel::item).
    pub(crate) items: RefCell<Vec<T>>,
    /// The listener registry + re-entrant guard (consumed, not
    /// redefined here). `subscribe` delegates to it; each mutator drives its
    /// `notify`.
    notifier: Notifier<ListChange>,
}

impl<T> VecModel<T> {
    /// Append `value` at the tail.
    ///
    /// Emits [`ListChange::Inserted`]`{ start: old_len, len: 1 }`, where
    /// `old_len` is the length captured **before** the push (the new item's
    /// index) — synchronously, before returning.
    pub fn push(&self, value: T) {
        // `start` = the pre-push length = the new item's index.
        let start = self.items.borrow().len();
        self.items.borrow_mut().push(value);
        self.notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }

    /// Insert `value` at `index`, shifting later items up by one.
    ///
    /// Emits [`ListChange::Inserted`]`{ start: index, len: 1 }` synchronously,
    /// before returning. Panics if `index > len()` — `Vec::insert`'s
    /// own bounds semantics (documented, not a silent no-op).
    pub fn insert(&self, index: usize, value: T) {
        self.items.borrow_mut().insert(index, value);
        self.notifier.notify(&ListChange::Inserted {
            start: index,
            len: 1,
        });
    }

    /// Remove and return the item at `index`, shifting later items down by one.
    ///
    /// Emits [`ListChange::Removed`]`{ start: index, len: 1 }` synchronously,
    /// before returning. Returns the removed `T` (mirrors
    /// `Vec::remove`). Panics if `index >= len()` — `Vec::remove`'s own bounds
    /// semantics.
    pub fn remove(&self, index: usize) -> T {
        // Remove FIRST (so the borrow is released before notify), capturing the
        // removed value to hand back to the caller. `Vec::remove` panics on an
        // out-of-bounds index (DD-03f).
        let removed = self.items.borrow_mut().remove(index);
        self.notifier.notify(&ListChange::Removed {
            start: index,
            len: 1,
        });
        removed
    }

    /// Replace the item at `index` in place; positions are unchanged.
    ///
    /// Emits [`ListChange::Updated`]`{ start: index, len: 1 }` synchronously,
    /// before returning. Panics if `index >= len()` — the indexing
    /// `Vec` bounds semantics.
    pub fn update(&self, index: usize, value: T) {
        self.items.borrow_mut()[index] = value;
        self.notifier.notify(&ListChange::Updated {
            start: index,
            len: 1,
        });
    }

    /// Relocate the single item at `from` so it ends up at index `to`.
    ///
    /// The one reorder mutator. Semantically it
    /// **removes** the item at `from` and **re-inserts** it at `to` in the
    /// post-removal coordinate space — i.e. `let v = items.remove(from);
    /// items.insert(to, v)` — matching the documented `Moved` contract
    /// ("`from` shifts to `to` after the implicit removal+insertion") and the
    /// `{from, to}` geometry `SortedListModel`
    /// already emits.
    ///
    /// Emits [`ListChange::Moved`]`{ from, to, len: 1 }` synchronously, before
    /// returning — **unless** `from == to`, which is a **no-op**:
    /// removing then re-inserting at the same index restores the identical
    /// vector, so no observable change occurred and nothing is emitted (like
    /// `clear()` on an empty model; it also spares every `Filtered`/`Sorted`
    /// downstream a full-rebuild `Reset` for a non-change).
    ///
    /// # Panics
    ///
    /// Panics if `from >= len()` or `to >= len()` — both indices must be in
    /// `[0, len)` (after removing one row the post-removal length is `len - 1`,
    /// so the last legal destination is `len - 1`). The bounds are validated
    /// **before** any mutation, so an out-of-range call leaves the model
    /// unchanged and emits nothing — never a torn state where the row was
    /// removed but the re-insert panicked (contrast the raw `Vec::remove` +
    /// `Vec::insert` sequence, which would leave the item removed).
    pub fn move_item(&self, from: usize, to: usize) {
        // Validate BOTH indices up front (atomic: no partial mutation on an OOB
        // call). `move_item` does two Vec ops, so unlike the single-op mutators
        // it cannot lean on `Vec`'s own panic-before-mutation guarantee.
        let len = self.items.borrow().len();
        assert!(
            from < len,
            "move_item: from index (is {from}) must be < len (is {len})"
        );
        assert!(
            to < len,
            "move_item: to index (is {to}) must be < len (is {len})"
        );
        if from == to {
            // No observable change (DD-03b no-op): remove-then-reinsert at the
            // same index is the identity permutation.
            return;
        }
        {
            // Scope the mutable borrow so it is released BEFORE `notify` (a
            // listener may read the model via `len`/`item`).
            let mut items = self.items.borrow_mut();
            let value = items.remove(from);
            items.insert(to, value);
        }
        self.notifier
            .notify(&ListChange::Moved { from, to, len: 1 });
    }

    /// Remove every item.
    ///
    /// Emits [`ListChange::Removed`]`{ start: 0, len: old_len }` when the model
    /// is **non-empty** (`old_len` = the length captured **before** clearing) —
    /// the *composable* removal a proxy can translate precisely, not a `Reset`.
    /// When the model is **already empty**
    /// this is a **no-op**: nothing is emitted (no observable change occurred).
    pub fn clear(&self) {
        self.truncate(0);
    }

    /// Remove the tail in one model notification. A length at or above the
    /// current length is a no-op, matching `Vec::truncate`.
    pub fn truncate(&self, len: usize) {
        let old_len = self.items.borrow().len();
        if len >= old_len {
            return;
        }
        self.items.borrow_mut().truncate(len);
        self.notifier.notify(&ListChange::Removed {
            start: len,
            len: old_len - len,
        });
    }
}

impl<T: Clone + PartialEq + 'static> VecModel<T> {
    /// Share one key index across editable item bindings. Keep this handle in
    /// application state and call [`KeyedItems::item`] for each editor.
    /// The key function and key equality/hash must be pure. Keys must not be
    /// reused for different entities; restoring the same entity is permitted.
    /// See [`KeyedItems`] for lookup costs and lifecycle semantics.
    pub fn keyed<K: Clone + Eq + std::hash::Hash + 'static>(
        self: &std::rc::Rc<Self>,
        key_of: impl Fn(&T) -> K + 'static,
    ) -> KeyedItems<T, K> {
        KeyedItems::new(self.clone(), key_of)
    }
}

/// Seed a [`VecModel`] from an existing `Vec<T>` — the
/// `VecModel::from(vec![1, 2, 3])` one-liner.
///
/// The model starts with **no** registered listeners (an empty registry); the
/// seed items are installed without emitting a change (there is no subscriber
/// to observe construction).
impl<T> From<Vec<T>> for VecModel<T> {
    fn from(items: Vec<T>) -> Self {
        VecModel {
            items: RefCell::new(items),
            notifier: Notifier::new(),
        }
    }
}

/// An empty [`VecModel`] — the `VecModel::<Contact>::default()` form: empty
/// items and an empty listener registry.
impl<T> Default for VecModel<T> {
    fn default() -> Self {
        VecModel {
            items: RefCell::new(Vec::new()),
            notifier: Notifier::new(),
        }
    }
}

impl<T: Clone + 'static> ListModel for VecModel<T> {
    type Item = T;

    fn len_untracked(&self) -> usize {
        self.items.borrow().len()
    }

    fn item_untracked(&self, index: usize) -> Option<T> {
        // `Vec::get` returns `None` for any `index >= len` — handling both the
        // one-past-the-end and `usize::MAX` boundaries with no panic and no
        // wrap. `cloned()` yields the actual stored `T` (requires `T: Clone`).
        self.items.borrow().get(index).cloned()
    }

    // `is_empty()` is NOT overridden: the trait default `len() == 0`
    // (`docs/MODEL_VIEW.md:77`) is correct and free for a `Vec` backing
    // (DD-03c).
}

impl<T: Clone + 'static> crate::ModelPublisher for VecModel<T> {
    type Change = crate::ListChange;

    fn notifier(&self) -> crate::Notifier<crate::ListChange> {
        self.notifier.clone()
    }
}

#[cfg(test)]
// KEEP+EXCLUDE (mtcf/close, coverage): this in-source test module is
// SCAFFOLDING, not production. `#[coverage(off)]` (cfg-gated to nightly
// coverage runs only, so 1.96 still builds) keeps its test-only branches
// (never-fire subscriber closures, `_ => panic!()`/`if let Variant` capture
// arms) out of the PRODUCTION branch/region count. The production code these
// tests EXERCISE is instrumented elsewhere and still counted.
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;
    use crate::ModelChannels;
    use std::cell::RefCell as StdRefCell;
    use std::rc::Rc;

    /// A `From` round-trip preserves the seeded items in order (read-surface
    /// sanity, exercised through the real `len`/`item` bodies).
    #[test]
    fn from_vec_seeds_items_in_order() {
        let model = VecModel::from(vec![10, 20, 30]);
        assert_eq!(model.len(), 3);
        assert_eq!(model.item(0), Some(10));
        assert_eq!(model.item(1), Some(20));
        assert_eq!(model.item(2), Some(30));
    }

    /// `Default` yields an empty, subscribable model.
    #[test]
    fn default_is_empty_and_subscribable() {
        let model = VecModel::<i32>::default();
        assert_eq!(model.len(), 0);
        assert!(model.is_empty());

        // A subscriber on the default model still receives mutations.
        let buf: Rc<StdRefCell<Vec<ListChange>>> = Rc::new(StdRefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = model.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });
        model.push(7);
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Inserted { start: 0, len: 1 }]
        );
    }

    /// `clear()` on an already-empty model is a no-op: nothing is emitted
    ///. Pinned here at the unit level in addition to the W-03.1
    /// integration witness.
    #[test]
    fn clear_on_empty_emits_nothing() {
        let model = VecModel::<i32>::default();
        let buf: Rc<StdRefCell<Vec<ListChange>>> = Rc::new(StdRefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = model.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });
        model.clear();
        assert!(
            buf.borrow().is_empty(),
            "clear() on an empty model must emit nothing (DD-03b no-op)"
        );
    }

    /// `clear()` on a non-empty model emits `Removed { start: 0, len: old_len }`
    /// with `old_len` captured BEFORE clearing.
    #[test]
    fn clear_on_nonempty_emits_removed_with_pre_clear_len() {
        let model = VecModel::from(vec![1, 2, 3, 4]);
        let buf: Rc<StdRefCell<Vec<ListChange>>> = Rc::new(StdRefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = model.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });
        model.clear();
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Removed { start: 0, len: 4 }],
            "clear() emits Removed {{ start: 0, len: pre-clear len }} (DD-03b)"
        );
        assert_eq!(model.len(), 0);
    }

    /// `move_item(from, to)` (from != to) emits exactly one
    /// `Moved { from, to, len: 1 }` and reorders the backing (remove-then-insert
    /// in post-removal space).
    #[test]
    fn move_item_emits_moved_and_reorders() {
        let model = VecModel::from(vec![10, 20, 30, 40]);
        let buf: Rc<StdRefCell<Vec<ListChange>>> = Rc::new(StdRefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = model.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });
        model.move_item(0, 2);
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Moved {
                from: 0,
                to: 2,
                len: 1
            }]
        );
        assert_eq!(
            (0..model.len())
                .map(|i| model.item(i).unwrap())
                .collect::<Vec<_>>(),
            vec![20, 30, 10, 40]
        );
    }

    /// `move_item(i, i)` is a no-op: emits nothing, order unchanged.
    #[test]
    fn move_item_same_index_is_noop() {
        let model = VecModel::from(vec![1, 2, 3]);
        let buf: Rc<StdRefCell<Vec<ListChange>>> = Rc::new(StdRefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = model.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });
        model.move_item(1, 1);
        assert!(
            buf.borrow().is_empty(),
            "move_item(i, i) must emit nothing (no observable change)"
        );
    }

    /// An out-of-range `to` panics BEFORE any mutation (atomic — no torn state).
    #[test]
    #[should_panic(expected = "move_item: to index")]
    fn move_item_oob_to_panics_before_mutating() {
        let model = VecModel::from(vec![1, 2, 3]);
        model.move_item(0, 3); // to == len is out of range
    }

    /// `remove` returns the removed value (DD-03f, mirrors `Vec::remove`) AND
    /// emits `Removed { start: index, len: 1 }`.
    #[test]
    fn remove_returns_value_and_emits_removed() {
        let model = VecModel::from(vec![10, 20, 30]);
        let buf: Rc<StdRefCell<Vec<ListChange>>> = Rc::new(StdRefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = model.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });
        let got = model.remove(1);
        assert_eq!(got, 20, "remove returns the removed value");
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Removed { start: 1, len: 1 }]
        );
        assert_eq!(model.item(1), Some(30));
    }
    #[test]
    fn truncate_batches_tail_removal_and_ignores_growth() {
        let model = Rc::new(VecModel::from(vec![1, 2, 3, 4]));
        let changes = Rc::new(StdRefCell::new(Vec::new()));
        let output = changes.clone();
        let observed_model = model.clone();
        let _subscription = model.subscribe(move |change| {
            assert_eq!(
                observed_model.len(),
                2,
                "subscriber sees the complete truncation"
            );
            assert_eq!(observed_model.item(1), Some(2));
            output.borrow_mut().push(change.clone())
        });
        model.truncate(2);
        model.truncate(8);
        assert_eq!(model.len(), 2);
        assert_eq!(model.item(1), Some(2));
        assert_eq!(
            *changes.borrow(),
            vec![ListChange::Removed { start: 2, len: 2 }]
        );
    }
    #[test]
    fn reentrant_truncate_rebuilds_listeners_already_observing_the_final_state() {
        let model = Rc::new(VecModel::from(vec![1, 2]));
        let mutate = model.clone();
        let _mutator = model.subscribe(move |change| {
            if matches!(change, ListChange::Inserted { .. }) {
                mutate.truncate(1);
            }
        });
        let changes = Rc::new(StdRefCell::new(Vec::new()));
        let output = changes.clone();
        let _observer = model.subscribe(move |change| {
            output.borrow_mut().push(change.clone());
        });
        model.push(3);
        assert_eq!(model.len(), 1);
        assert_eq!(model.item(0), Some(1));
        assert_eq!(
            *changes.borrow(),
            vec![ListChange::Reset, ListChange::Reset],
            "reentrant tail removal must reach later listeners in FIFO order"
        );
        model.truncate(1);
        model.truncate(9);
        assert_eq!(changes.borrow().len(), 2, "no-op truncations emit nothing");
    }
}
