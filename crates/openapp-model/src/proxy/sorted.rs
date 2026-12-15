//! [`SortedListModel`] — a comparator-sorted proxy view over an inner
//! [`ListModel`].
//!
//! A `SortedListModel<M>` presents the rows of an inner `M` in the order
//! defined by a comparator `order: FnMut(&M::Item, &M::Item) -> Ordering`. It is
//! a pure **indirection** — it stores no copy of `M::Item`. An **indirection
//! map** (`indirection: RefCell<Vec<usize>>`, outer-position → inner-index, kept
//! **sorted** by `order`, DD-40a) is the single source of truth for the outer
//! view: [`len`](SortedListModel::len) reads its length,
//! [`item`](SortedListModel::item) re-queries `inner.item(indirection[outer])`.
//!
//! Unlike [`FilteredListModel`](crate::FilteredListModel), the indirection is a
//! **permutation, not a filter** (DD-40f): `len() == inner.len()` always —
//! sorting reorders, drops nothing, so every inner index appears in the
//! indirection exactly once.
//!
//! # Incremental change translation
//!
//! The proxy registers one listener on the inner model. Per inner
//! [`ListChange`] it maintains `indirection` **incrementally** — never a full
//! re-sort outside the initial build / inner `Reset` — and emits the translated
//! outer change:
//!
//! - **`Inserted { start, len }`** — shift every stored inner-index `>= start`
//!   up by `len` (the inserted rows pushed them down inner-side); then for each
//!   new inner index, `binary_search_by` over the indirection (with the DD-40b
//!   tie-break) and `Vec::insert` at the found outer position. **O(log n)
//!   comparator calls per inserted row — NO full re-sort** (DD-40a,
//!   `docs/MODEL_VIEW.md:310`). Emits one `Inserted { start: outer_pos, len: 1 }`
//!   per inserted row.
//! - **`Removed { start, len }`** — remove the outer entries whose stored
//!   inner-index is in `[start, start+len)`; shift every surviving stored
//!   inner-index `>= start+len` down by `len`. Emits one `Removed` range when
//!   the outer positions are contiguous, otherwise one `Reset`.
//! - **`Updated { start, len }`** (OWNER-LOCKED, DD-40c revised) — the updated
//!   key may change a row's sort position. The proxy always emits an
//!   **`Updated { start: from, len: 1 }`** first, at the row's CURRENT (pre-move)
//!   outer position, to announce the in-place **content** change explicitly
//!   (`Moved` is purely positional and says nothing
//!   about a row's content, so a content change is never communicated implicitly
//!   through it). Then:
//!     - if the row is still in a **legal** sorted position with respect to its
//!       live neighbours (`prev <= self <= next`) — which is always the case when
//!       the sort key did NOT change — nothing else is emitted and the row stays
//!       put (DD-40b: equal keys preserve insertion order — a no-op relocation
//!       would re-run the insert tie-break and teleport the row to the bottom of
//!       its tie group);
//!     - otherwise the proxy **re-locates** the row internally by
//!       *remove-old-indirection-entry + binary-search-insert-at-new* (keeps the
//!       indirection sorted) and emits **one** `Moved { from, to, len: 1 }` AFTER
//!       the `Updated`.
//!   It is **never** `Removed`+`Inserted` as the outer change (the remove+insert
//!   is the internal relocation *mechanism*, not the emitted change). The
//!   `Updated`-then-`Moved` ordering is load-bearing: each emitted change must be
//!   valid against the live view state at the instant it fires (the crate's
//!   lockstep-replay property), and the `Updated` names the row at the position it
//!   still occupies.
//! - **`Reset` / `Moved`** — **downgrade**: rebuild the whole indirection with
//!   one `sort_by` (DD-40d), emit one outer `Reset` (views rebuild from scratch,
//!   `docs/MODEL_VIEW.md:100-102`).
//!
//! # Stability — equal keys preserve insertion order (DD-40b)
//!
//! `binary_search_by` over a run of equal keys returns *an* index in the run,
//! not necessarily the end. The proxy's search comparator treats "equal sort
//! key" as [`Ordering::Greater`] so the `Vec::insert` lands at the **end** of
//! the equal run — each later-inserted equal-key row sits after the existing
//! equals: the sort is stable, so equal keys render in insertion order.
//!
//! # Comparator is `FnMut` (DD-40e / DD1)
//!
//! `order` is `Box<dyn FnMut(&M::Item, &M::Item) -> Ordering>` (not `Fn`). It is
//! called through `sort_by` (initial build / `Reset` downgrade) and
//! `binary_search_by` (incremental insert / `Updated` relocate) — both accept
//! `FnMut`. The proxy holds the comparator behind a `RefCell` so each call site
//! borrows it mutably. This is load-bearing for the W-40.1 witness: its
//! comparator closes over a `Cell<usize>` it bumps on every invocation, so the
//! count of comparator calls on the incremental-insert path is observable as
//! real work done.
//!
//! # No signal edge (DD-40g)
//!
//! `SortedListModel` is pure `std` over the model substrate
//! (`RefCell`/`Cell`/`Rc`/`Vec`/[`std::cmp::Ordering`]). It adds no
//! `Cargo.toml` dependency — the `openapp-signals` edge is
//! [`FilteredListModel`](crate::FilteredListModel)'s, not this proxy's.
//!
//! [`FilteredListModel`]: crate::FilteredListModel
//! [`ListModel`]: crate::ListModel
//! [`ListChange`]: crate::ListChange

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::{Rc, Weak};

use crate::list::{ListChange, ListModel};
use crate::subscription::Notifier;
use crate::Subscription;

/// The boxed comparator type carried by a [`SortedListModel`].
///
/// `FnMut` (DD-40e / DD1): a real comparator may close over mutable state (e.g.
/// the W-40.1 witness's call counter). `sort_by` and `binary_search_by` both
/// accept an `FnMut` closure, so the proxy borrows this box mutably at each
/// call site.
type Order<I> = Box<dyn FnMut(&I, &I) -> Ordering>;

/// The shared, interior-mutable core of a [`SortedListModel`].
///
/// Lives behind an `Rc` so the inner-change listener — owned by the *inner*
/// model's registry — can reach it (via a `Weak`, to stay cycle-free) and
/// mutate `indirection` + drive the outer `notifier` from inside the callback.
/// The proxy handle holds the strong `Rc`; the inner listener holds only a
/// `Weak`.
struct SortedCore<M: ListModel> {
    /// The inner model. Owned by the proxy (through this `Rc`-shared core); the
    /// proxy is a pure indirection over it (DD-40a). `item()` re-queries it.
    inner: M,
    /// The boxed comparator (DD-40e). Behind a `RefCell` so the `sort_by` /
    /// `binary_search_by` call sites can borrow it mutably (`FnMut`).
    order: RefCell<Order<M::Item>>,
    /// The indirection map (DD-40a): for each outer position, the inner-index of
    /// the row that occupies it, kept **sorted** by `order`. The single source
    /// of truth for the outer view; `len()`/`item()` read it, every inner-change
    /// handler maintains it incrementally. A **permutation** of `0..inner.len()`
    /// (DD-40f): every inner index appears exactly once.
    indirection: RefCell<Vec<usize>>,
    /// The proxy's OWN listener registry + re-entrant guard. The outer
    /// `subscribe` delegates here; the change-translation
    /// handler drives its `notify`. A separate `Notifier` instance from the
    /// inner model's, so the inner-notify pass and the outer-notify pass have
    /// independent `notifying` flags (no false re-entrancy trip).
    notifier: Notifier<ListChange>,
}

impl<M: ListModel> SortedCore<M> {
    /// Compare the inner rows at inner indices `a` and `b` through the boxed
    /// comparator. Returns [`Ordering::Equal`] if either row is unmaterialized
    /// (`item()` is `None`) — defensive; the production inner models
    /// (`VecModel`) always materialize.
    fn compare_inner(&self, a: usize, b: usize) -> Ordering {
        match (self.inner.item_untracked(a), self.inner.item_untracked(b)) {
            (Some(ia), Some(ib)) => (self.order.borrow_mut())(&ia, &ib),
            // Forward-compat for async/lazy inner models whose `item()` returns
            // `None` (docs/MODEL_VIEW.md); materialized production models (e.g.
            // `VecModel`) never hit this — every inner index is always `Some`.
            // The `(Some, Some)` arm is the reachable, tested path; this `_`
            // fallthrough is the panic-free ordering for an unmaterialized row.
            // It is KEPT, not pruned: dropping it would make the proxy panic on
            // the first lazy/unmaterialized inner model.
            //
            // NOT a mutation carve-out. The cargo-mutants mutant that deletes the
            // `(Some, Some)` arm (forcing every compare through this fallthrough)
            // is KILLED by the ordering unit tests: with VecModel always `Some`,
            // collapsing the comparator to `Equal` leaves the input unsorted, and
            // `initial_build_sorts_the_inner_rows` /
            // `inner_insert_lands_at_its_sorted_outer_position` detect it.
            _ => Ordering::Equal,
        }
    }

    /// Rebuild the whole indirection from a single `sort_by` over
    /// `0..inner.len()` (DD-40d). Used at construction and on the inner `Reset` /
    /// `Moved` downgrade path. This is the **only** full-sort path — the
    /// incremental `Inserted` / `Updated` handlers never call it (DD-40a).
    ///
    /// The sort is **stable** (`Vec::sort_by` is a stable sort), so equal keys
    /// retain their `0..n` inner order — consistent with the DD-40b incremental
    /// tie-break.
    fn rebuild_sorted(&self) {
        let n = self.inner.len_untracked();
        let mut indirection = self.indirection.borrow_mut();
        indirection.clear();
        indirection.extend(0..n);
        // Sort the indirection by comparing the inner items the indices point
        // at. `sort_by` is stable: equal keys keep their inner-index order.
        let mut order = self.order.borrow_mut();
        let inner = &self.inner;
        indirection.sort_by(
            |&a, &b| match (inner.item_untracked(a), inner.item_untracked(b)) {
                (Some(ia), Some(ib)) => order(&ia, &ib),
                // Identical to `compare_inner` — forward-compat for async/lazy inner
                // models whose `item()` returns `None` (docs/MODEL_VIEW.md);
                // materialized production models never reach it. The `(Some, Some)`
                // arm is the reachable, tested rebuild path; this `_` fallthrough is
                // the panic-free ordering for an unmaterialized row during a full
                // re-sort. KEPT, not pruned.
                //
                // NOT a mutation carve-out. The cargo-mutants mutant that deletes the
                // `(Some, Some)` arm is KILLED by the ordering unit tests: collapsing
                // the rebuild's `sort_by` comparator to `Equal` leaves the inner rows
                // in identity order, which `initial_build_sorts_the_inner_rows` /
                // `inner_remove_drops_the_sorted_outer_slot` detect.
                _ => Ordering::Equal,
            },
        );
    }

    /// Find the outer position at which a new inner row `new_inner_idx` should be
    /// inserted to keep the indirection sorted, with the DD-40b stability
    /// tie-break: equal sort keys land **after** the existing equal run
    /// (preserving insertion order among equal keys).
    ///
    /// The search compares the inner item at each probed indirection slot against
    /// the inner item at `new_inner_idx`; an `Equal` comparison is forced to
    /// [`Ordering::Less`] so `binary_search_by` always reports "go right",
    /// driving the resolved insert position to the end of the equal run.
    /// `binary_search_by` returns `Err(pos)` for the not-found case — which is
    /// always, since we never report `Equal` — and `pos` is the stable insert
    /// index.
    fn stable_insert_pos(&self, indirection: &[usize], new_inner_idx: usize) -> usize {
        // `binary_search_by`'s closure receives each probed *element* (here, the
        // stored inner-index `probe`). We compare the inner item at `probe`
        // against the inner item at `new_inner_idx`.
        let result = indirection.binary_search_by(|&probe| {
            match self.compare_inner(probe, new_inner_idx) {
                // Equal sort key → treat the probe as strictly LESS than the new
                // row, so the search continues right and the insert lands AFTER
                // the equal run (DD-40b stability).
                Ordering::Equal => Ordering::Less,
                other => other,
            }
        });
        // We never return `Ordering::Equal`, so `binary_search_by` never finds an
        // exact match: the result is always `Err(pos)`, where `pos` is the stable
        // insert index. `unwrap_or_else(|p| p)` extracts it (the `Ok` arm is
        // unreachable but handled for totality).
        result.unwrap_or_else(|pos| pos)
    }

    /// Like [`stable_insert_pos`](Self::stable_insert_pos), but **excludes** the
    /// inner indices in `[excl_start, excl_end)` from the comparison while still
    /// returning the insert position in the **full** `indirection` coordinate
    /// space.
    ///
    /// This is the multi-row `Updated` relocation primitive (see
    /// [`on_inner_updated`](Self::on_inner_updated)). When a batch of rows is
    /// relocated one at a time, the rows still ahead of the current one in the
    /// batch carry their NEW values but sit at their OLD positions — so they are
    /// out of order with respect to the live comparator and would corrupt a plain
    /// `binary_search_by`. Excluding exactly that pending range leaves a slice
    /// (unchanged rows + already-relocated batch rows) that *is* sorted by the
    /// live comparator, so the binary search is valid.
    ///
    /// The search runs over the filtered slice; the resolved position is then
    /// mapped back to the full indirection by anchoring on the slice element at
    /// (or just before) the resolved index. When `excl_start >= excl_end` the
    /// exclusion set is empty and this is exactly `stable_insert_pos`.
    fn stable_insert_pos_excluding(
        &self,
        indirection: &[usize],
        new_inner_idx: usize,
        excl_start: usize,
        excl_end: usize,
    ) -> usize {
        // Fast path / single-row batch: nothing to exclude → the plain search.
        if excl_start >= excl_end {
            return self.stable_insert_pos(indirection, new_inner_idx);
        }

        let is_pending = |&probe: &usize| probe >= excl_start && probe < excl_end;

        // The comparison slice: the indirection with every pending batch row
        // removed. It is sorted by the live comparator (its members all sit at
        // their correct live positions), so `stable_insert_pos` over it is valid.
        let comp: Vec<usize> = indirection
            .iter()
            .copied()
            .filter(|p| !is_pending(p))
            .collect();
        let pos_in_comp = self.stable_insert_pos(&comp, new_inner_idx);

        // Map `pos_in_comp` back into the full `indirection`:
        //   * if it lands at the end of `comp`, the row goes AFTER the full-index
        //     position of the last comp element (or at 0 when `comp` is empty —
        //     every other row in this batch, nothing else);
        //   * otherwise it goes AT the full-index position of the comp element it
        //     would precede.
        // `position` finds the anchor's slot in the full indirection (the comp
        // elements appear in the same relative order in both).
        if pos_in_comp == comp.len() {
            match comp.last() {
                Some(&anchor) => indirection
                    .iter()
                    .position(|&p| p == anchor)
                    .map_or(0, |i| i + 1),
                None => 0,
            }
        } else {
            let anchor = comp[pos_in_comp];
            indirection
                .iter()
                .position(|&p| p == anchor)
                .unwrap_or(indirection.len())
        }
    }

    /// Translate one inner [`ListChange`] into the outer view: maintain
    /// `indirection` incrementally and emit the corresponding outer change(s).
    /// This is the body of the listener the proxy registers on the inner model
    /// (DD6).
    fn handle_inner_change(&self, change: &ListChange) {
        match *change {
            ListChange::Inserted { start, len } => self.on_inner_inserted(start, len),
            ListChange::Removed { start, len } => self.on_inner_removed(start, len),
            ListChange::Updated { start, len } => self.on_inner_updated(start, len),
            // `Moved` reorders inner positions; v0.1 has no incremental patch for
            // it, so a `Moved` (now emitted by `VecModel::move_item`, and by any
            // inner proxy) downgrades to the safe full re-sort + one outer
            // `Reset`. `Reset` likewise — and any future `#[non_exhaustive]`
            // inner variant routes here too (DD-40d).
            _ => self.on_inner_reset(),
        }
    }

    /// Inner `Inserted { start, len }` (DD-40a): indices `>= start` shifted up by
    /// `len` inner-side. Shift the stored inner-indices, then binary-search-insert
    /// each new inner row at its stable outer position (DD-40b tie-break), emitting
    /// one outer `Inserted { start: outer_pos, len: 1 }` per inserted row. **No
    /// full re-sort** — this is the path W-40.1's comparator counter observes.
    ///
    /// # Lockstep emit — the batched-run replay-consistency contract (DD-40a)
    ///
    /// A batched `Inserted { start, len >= 2 }` (a custom inner emitting a run in
    /// one event; `VecModel` only ever emits `len == 1`) must yield an outer
    /// change stream that **replays incrementally**: applying the per-row
    /// `Inserted { outer_pos, 1 }` events to a fresh `Vec` one at a time must
    /// reconstruct the live rendered view. That holds **iff** each emit's
    /// `outer_pos` is the row's position in the live outer view *at the moment it
    /// fires* — i.e. against the indirection holding exactly the rows inserted so
    /// far. So each row is inserted into the indirection **and** its `Inserted`
    /// emitted in lockstep, before moving to the next row (mirroring the lockstep
    /// [`on_inner_updated`](Self::on_inner_updated)).
    ///
    /// Collecting every row's position against a *partially-built* indirection and
    /// firing the emits in a separate pass (as an earlier revision did) computes
    /// each position against a different intermediate state than a one-at-a-time
    /// consumer sees, so a later row inserted *before* an earlier-emitted one
    /// invalidates that earlier `outer_pos` — the stream then replays to the wrong
    /// (and, behind a `FilteredListModel` keep-even layer, an internally
    /// inconsistent) view even though the final `item()` sweep is correct.
    fn on_inner_inserted(&self, start: usize, len: usize) {
        // (a) Shift every stored inner-index >= start up by `len`: the inner rows
        //     at/after `start` moved up to make room for the inserted run.
        {
            let mut indirection = self.indirection.borrow_mut();
            for inner_idx in indirection.iter_mut() {
                if *inner_idx >= start {
                    *inner_idx += len;
                }
            }
        }

        // (b) For each newly-inserted inner index, in ascending inner-index order,
        //     binary-search-insert it into the (now-shifted) indirection at its
        //     stable sorted position AND emit its outer `Inserted` in lockstep,
        //     before processing the next row. Each iteration releases the
        //     `indirection` borrow before `notify`, so the listener observes the
        //     live post-insert view; `outer_pos` is therefore the position in the
        //     outer view as it stands after every prior batch row has landed — the
        //     exact coordinate a one-at-a-time downstream consumer replays against.
        for offset in 0..len {
            let new_inner_idx = start + offset;
            let outer_pos = {
                let indirection = self.indirection.borrow();
                self.stable_insert_pos(&indirection, new_inner_idx)
            };
            self.indirection
                .borrow_mut()
                .insert(outer_pos, new_inner_idx);
            // Emit with no `indirection` borrow held, in lockstep with the insert
            // above so the emitted stream is replay-consistent across the batch.
            self.notifier.notify(&ListChange::Inserted {
                start: outer_pos,
                len: 1,
            });
        }
    }

    /// Remove the affected indirection entries and shift surviving inner indices.
    /// Publish the committed view once: a contiguous outer removal is one
    /// `Removed` range, while scattered outer removals require `Reset`.
    ///
    /// The inner model has already removed every affected row, so intermediate
    /// views cannot still query those rows. Emitting separate deltas after the
    /// complete mutation would let a newly attached subscriber snapshot the final
    /// view and then incorrectly apply the remaining deltas to that snapshot.
    fn on_inner_removed(&self, start: usize, len: usize) {
        let end = start.saturating_add(len);

        // Domain guard (DD-40f): the indirection is a permutation of the inner
        // indices `0..old_inner_len`, and `indirection.len()` equals that length
        // here (it has not been mutated yet). A removed inner range must lie
        // within `0..indirection.len()`; an out-of-domain payload (`start + len`
        // beyond the domain, or `saturating_add` capped from an overflow) cannot
        // be described positionally. Route it to the safe full rebuild rather
        // than compute with it — an unchecked `start + len` panics in debug and,
        // in release, wraps and corrupts the permutation (a duplicated row plus
        // a dropped one). NEVER panic.
        if end > self.indirection.borrow().len() {
            self.on_inner_reset();
            return;
        }

        // Collect the outer positions whose stored inner-index falls in the
        // removed inner range, in ascending outer order.
        let removed_outer: Vec<usize> = {
            let indirection = self.indirection.borrow();
            indirection
                .iter()
                .enumerate()
                .filter(|&(_, &inner_idx)| inner_idx >= start && inner_idx < end)
                .map(|(outer, _)| outer)
                .collect()
        };

        // Remove those outer entries (highest-first so lower indices stay valid),
        // then shift the surviving stored inner-indices >= end down by `len`.
        {
            let mut indirection = self.indirection.borrow_mut();
            for &outer in removed_outer.iter().rev() {
                indirection.remove(outer);
            }
            for inner_idx in indirection.iter_mut() {
                if *inner_idx >= end {
                    *inner_idx -= len;
                }
            }
        }

        if let Some(&first) = removed_outer.first() {
            let count = removed_outer.len();
            let last = removed_outer[count - 1];
            if last - first == count - 1 {
                self.notifier.notify(&ListChange::Removed {
                    start: first,
                    len: count,
                });
            } else {
                self.notifier.notify(&ListChange::Reset);
            }
        }
    }

    /// Inner `Updated { start, len }` (OWNER-LOCKED, DD-40c revised): an in-place
    /// update may change a row's sort key and therefore its outer position. For
    /// each updated inner row the proxy emits the OUTER change(s):
    ///   - **always** one `Updated { start: from, len: 1 }` at the row's CURRENT
    ///     (pre-move) outer position, announcing the in-place **content** change
    ///     explicitly. `Moved` is documented as purely positional
    ///     and carries no "content changed" signal, so a
    ///     conformant incremental view that relocates a row on `Moved` WITHOUT
    ///     re-reading it would otherwise render stale content forever. The owner's
    ///     decision (superseding the earlier bare-`Moved` emit): communicate the
    ///     content change explicitly, never implicitly.
    ///   - **then**, only if the update actually moved the row (its post-update
    ///     value is no longer in a legal sorted position among its live
    ///     neighbours), one `Moved { from, to, len: 1 }` after **re-locating** it —
    ///     *remove the old indirection entry, binary-search-insert at the new
    ///     stable position* (the internal relocation mechanism that keeps the
    ///     indirection sorted). If the row is still legally positioned — always the
    ///     case when the sort key did not change — nothing further is emitted and
    ///     the row is NOT touched.
    ///
    /// It is **never** `Removed`+`Inserted` as the *outer* emit — the
    /// remove+insert is the internal mechanism, not the emitted change.
    ///
    /// # Why `Updated`-then-`Moved`, and why the legality gate
    ///
    /// The `Updated` is emitted BEFORE any relocation, so at the instant it fires
    /// the row still occupies `from` and a consumer that re-reads `item(from)`
    /// sees the fresh value — each change is valid against the live view state at
    /// the instant it fires (the crate's lockstep-replay property). An `Updated`
    /// naming the row's post-move position would violate that.
    ///
    /// The legality gate fixes a second defect: an update that did NOT change the
    /// sort key must not move the row (DD-40b, equal keys preserve insertion
    /// order). The old code unconditionally re-located via remove + stable insert,
    /// and the DD-40b insert tie-break (`Equal` forced to `Less`) then teleported
    /// the row to the bottom of its tie group even though nothing about its order
    /// changed. Gating relocation on `!is_in_legal_position` — `prev <= self <=
    /// next` under the live comparator against the row's current non-pending
    /// neighbours — leaves a legally-positioned row exactly where it is.
    ///
    /// # Multi-row batches — the not-yet-relocated rows must not poison the search
    ///
    /// An `Updated { start, len }` with `len >= 2` means the inner model already
    /// applied **every** row's new value before emitting (the documented in-place
    /// `Updated` contract). So when the proxy relocates the rows one at a time,
    /// the rows **later** in the batch are sitting at their *old* outer positions
    /// while already carrying their *new* values. A naive
    /// `stable_insert_pos(&full_indirection, …)` would compare the row being
    /// relocated against those stale-position/new-value rows — and
    /// `binary_search_by` requires its slice to be sorted by the comparison key,
    /// which it is **not** while a batch row is mid-flight. The result is a
    /// mis-located row and a permanently mis-sorted indirection.
    ///
    /// The fix: when relocating one batch row, **exclude the still-pending batch
    /// rows from the comparison slice** ([`stable_insert_pos_excluding`]). What
    /// remains — the unchanged rows plus the already-relocated batch rows — is
    /// genuinely sorted by the live comparator, so the binary search is valid;
    /// the resolved slot is then mapped back into the full indirection. The
    /// already-relocated rows correctly carry their new values; the excluded
    /// pending rows are picked up by their own later iteration. For the common
    /// single-row `len == 1` batch the exclusion set is empty, so this reduces
    /// **exactly** to the original remove-old + binary-search-insert relocation
    /// (and its `Moved`/`Updated` emit), preserving that contract verbatim.
    fn on_inner_updated(&self, start: usize, len: usize) {
        let end = start.saturating_add(len);

        // Domain guard (DD-40f): an in-place `Updated` does not change the inner
        // length, so the updated inner range must lie within `0..inner.len()`.
        // An out-of-domain payload (`start + len` beyond the domain, or
        // `saturating_add` capped from an overflow) routes to the safe full
        // rebuild — an unchecked `start + len` panics in debug. NEVER panic.
        if end > self.inner.len() {
            self.on_inner_reset();
            return;
        }

        // Process each updated inner row independently, in ascending inner-index
        // order. The rows still ahead of `inner_idx` in this batch
        // (`inner_idx + 1 .. end`) carry their new values but have NOT been
        // relocated yet, so they must be excluded from the comparison slice
        // (otherwise the binary search / legality check runs over an out-of-order
        // slice).
        for inner_idx in start..end {
            // Find the row's CURRENT outer position (its old slot in the sorted
            // indirection). It is present exactly once (permutation invariant,
            // DD-40f).
            let from = {
                let indirection = self.indirection.borrow();
                match indirection.iter().position(|&p| p == inner_idx) {
                    Some(pos) => pos,
                    // KEEP+EXCLUDE (mtcf/close, coverage): defensive panic-safety
                    // for a permutation-invariant violation that cannot occur —
                    // every inner index appears exactly once in the indirection
                    // (DD-40f), so `position` always finds `inner_idx`. We skip
                    // (not panic) for totality. KEPT, not pruned: dropping the arm
                    // would make a future invariant-violating model UB/panic
                    // instead of skip. Already mutation-excluded in spirit (the
                    // `None` half is unreachable); mirrored here for coverage. The
                    // `continue` is control flow, so `#[coverage(off)]` (which
                    // only attaches to fns/impls/mods) cannot carve this single
                    // arm — this comment is the documented region exclusion. It is
                    // a region/line miss only; it carries NO counted branch, so
                    // production branch coverage stays 100% regardless.
                    //
                    // NOT a mutation carve-out. The `replace == with !=` mutant
                    // on this `|&p| p == inner_idx` probe (column 58) IS KILLED by
                    // the unit suite: with `!=`, `position` returns the FIRST slot
                    // that is not `inner_idx`, so `from` is mis-located and the
                    // emitted Updated/Moved is wrong —
                    // `inner_update_that_moves_emits_one_moved` /
                    // `inner_update_that_does_not_move_emits_updated` detect it.
                    None => continue,
                }
            };

            // (1) Announce the in-place CONTENT change explicitly, at the row's
            //     CURRENT (pre-move) position, BEFORE any relocation. The row
            //     already carries its new inner value at `from`, so a consumer that
            //     re-reads `item(from)` during this synchronous notify sees the
            //     fresh value. `Moved` is purely positional (docs/MODEL_VIEW.md
            //     §3), so without this a view that relocates on `Moved` without
            //     re-reading would render stale content forever. Emitted with no
            //     `indirection` borrow held so a re-entrant listener can read the
            //     live view.
            self.notifier.notify(&ListChange::Updated {
                start: from,
                len: 1,
            });

            // (2) If the row is STILL in a legal sorted position among its live
            //     non-pending neighbours, the update did not change its order
            //     (always so when the sort key was untouched). Do NOT relocate:
            //     re-running the insert tie-break (`Equal` → `Less`) on a row that
            //     did not move would teleport it to the bottom of its equal-key
            //     run, violating DD-40b (equal keys preserve insertion order). The
            //     `Updated` above is the whole outer change.
            if self.is_in_legal_position(inner_idx, from, inner_idx + 1, end) {
                continue;
            }

            // (3) The row genuinely moved. Relocate it: remove the old entry
            //     (step 1), binary-search-insert at the new stable position over
            //     the now-`from`-less indirection, EXCLUDING the still-pending
            //     batch rows `[inner_idx + 1, end)` from the comparison so the
            //     searched slice is genuinely sorted by the live comparator (step
            //     2, DD-40b tie-break). `to` is the insert index in the
            //     full-length-after-removal indirection. For `len == 1` the pending
            //     range is empty and this is the plain `stable_insert_pos`.
            self.indirection.borrow_mut().remove(from);
            let to = {
                let indirection = self.indirection.borrow();
                // EQUIVALENT-MUTANT (the crate's one mutation carve-out, in
                // `.cargo/mutants.toml`): the `replace + with *` mutant on
                // `inner_idx + 1` (column 85) lowers `excl_start` to `inner_idx`,
                // additionally excluding the CURRENT row from `comp`. That row
                // was already `remove`d from `indirection` above, so it is absent
                // from the filtered slice either way — `comp`, `to`, and the
                // emitted stream are identical for every input. Behaviorally
                // equivalent, hence unkillable by definition (proven by
                // exhaustive enumeration); excluded, not band-aided.
                self.stable_insert_pos_excluding(&indirection, inner_idx, inner_idx + 1, end)
            };
            self.indirection.borrow_mut().insert(to, inner_idx);

            // Emit the `Moved` AFTER the `Updated`, in the coordinate space of the
            // live view at emit time: `from` is the position the row vacated; `to`
            // is the position it now occupies in the restored full-length
            // indirection. `from != to` here because a legally-positioned row was
            // already handled by the early `continue` above; the guard is a
            // belt-and-suspenders against a spurious self-move.
            if from != to {
                self.notifier
                    .notify(&ListChange::Moved { from, to, len: 1 });
            }
        }
    }

    /// True iff the row at outer position `from` (inner index `inner_idx`, which
    /// already carries its post-update value) is in a legal sorted position with
    /// respect to its nearest **non-pending** neighbours — i.e. `prev <= self`
    /// and `self <= next` under the live comparator, where `prev`/`next` skip any
    /// rows in the still-pending batch range `[excl_start, excl_end)`.
    ///
    /// Those pending rows carry their new values while still sitting at their old
    /// positions, so they are momentarily out of order and must not be used as
    /// ordering anchors — exactly the reason `stable_insert_pos_excluding` filters
    /// them. When `excl_start >= excl_end` (the common single-row batch) no row is
    /// pending and every neighbour is a valid anchor.
    ///
    /// When the row is legal the update did not change its relative order, so it
    /// must NOT be relocated (see [`on_inner_updated`](Self::on_inner_updated)):
    /// re-running the insert tie-break would teleport it to the bottom of its
    /// equal-key run, violating DD-40b.
    fn is_in_legal_position(
        &self,
        inner_idx: usize,
        from: usize,
        excl_start: usize,
        excl_end: usize,
    ) -> bool {
        let indirection = self.indirection.borrow();
        let is_pending = |probe: usize| probe >= excl_start && probe < excl_end;

        // Nearest non-pending neighbour to the LEFT must not sort AFTER self.
        let prev_ok = indirection[..from]
            .iter()
            .rev()
            .find(|&&p| !is_pending(p))
            .is_none_or(|&prev| self.compare_inner(prev, inner_idx) != Ordering::Greater);

        // Nearest non-pending neighbour to the RIGHT must not sort BEFORE self.
        let next_ok = indirection[from + 1..]
            .iter()
            .find(|&&p| !is_pending(p))
            .is_none_or(|&next| self.compare_inner(inner_idx, next) != Ordering::Greater);

        prev_ok && next_ok
    }

    /// Inner `Reset` / `Moved` (DD-40d): rebuild the whole indirection with one
    /// `sort_by` and emit one outer `Reset`.
    fn on_inner_reset(&self) {
        self.rebuild_sorted();
        self.notifier.notify(&ListChange::Reset);
    }
}

/// A comparator-sorted proxy view over an inner [`ListModel`].
/// Presents the inner rows in the order defined by a
/// comparator `order: FnMut(&M::Item, &M::Item) -> Ordering`, as a [`ListModel`]
/// in its own right — so it composes left-to-right with the other proxies
/// (`FilteredListModel::new(SortedListModel::new(model, cmp), pred)`,
/// `docs/MODEL_VIEW.md:303-305`).
///
/// # Indirection, not a copy (DD-40a / DD-40f)
///
/// The proxy stores **no** copy of `M::Item`. An indirection map (outer-position
/// → inner-index, kept sorted) is the single source of truth for the outer view;
/// [`item`](SortedListModel::item) re-queries `inner.item(inner_idx)`. The
/// indirection is a **permutation** of `0..inner.len()` — sorting reorders and
/// drops nothing, so `len() == inner.len()` always.
///
/// # Performance — incremental insert, no full re-sort (DD-40a)
///
/// An inner `Inserted` is translated to a `binary_search_by` + `Vec::insert`
/// into the indirection — **O(log n) comparator calls per row, never a full
/// re-sort** (`docs/MODEL_VIEW.md:310`). The only full `sort_by` is the initial
/// build (in [`new`](SortedListModel::new)) and the inner-`Reset` downgrade.
///
/// # Stability (DD-40b)
///
/// Equal sort keys preserve insertion order: the binary-search tie-break lands
/// each later equal-key row after the existing equal run.
///
/// [`Subscription`]: crate::Subscription
pub struct SortedListModel<M: ListModel> {
    /// The shared interior-mutable core. The inner-change listener (held by the
    /// inner model's registry) reaches it via a `Weak`; this handle holds the
    /// strong `Rc`.
    core: Rc<SortedCore<M>>,
    /// The subscription registered on the inner model (DD2/DD3). Held so the
    /// proxy's `Drop` unsubscribes the inner listener (the inner-change handler
    /// stops firing once the proxy is gone — a dedicated witness verifies this
    /// chain). Stored even though it is only read by `Drop`.
    #[allow(dead_code)]
    inner_sub: Subscription,
}

impl<M: ListModel> SortedListModel<M> {
    /// Construct a [`SortedListModel`] over `inner`, ordered by `order`
    /// (`docs/MODEL_VIEW.md:303`). Builds the initial indirection with **one**
    /// full `sort_by` (the single full sort the performance contract allows —
    /// DD-40a, the incremental path handles every subsequent inner mutation),
    /// then registers the inner-change handler.
    ///
    /// `order` is `FnMut` (DD-40e): the comparator may close over mutable state.
    pub fn new(inner: M, order: impl FnMut(&M::Item, &M::Item) -> Ordering + 'static) -> Self {
        let core = Rc::new(SortedCore {
            inner,
            order: RefCell::new(Box::new(order)),
            indirection: RefCell::new(Vec::new()),
            notifier: Notifier::new(),
        });
        // Build the initial indirection once (the single allowed full sort).
        core.rebuild_sorted();

        // Register the inner-change handler on the inner model. The closure
        // captures a `Weak` to the core (cycle-free: the inner model holds this
        // closure, the core holds the inner model; a strong `Rc` here would
        // leak). On each inner change it upgrades the `Weak` — if the proxy is
        // still alive — and translates the change. The upgrade is funnelled
        // through `dispatch_inner_change`, whose `weak.upgrade()` `None` arm is a
        // KEEP+EXCLUDE structurally-unreachable guard (see that helper).
        let weak: Weak<SortedCore<M>> = Rc::downgrade(&core);
        let inner_sub = core
            .inner
            .subscribe(move |change: &ListChange| dispatch_inner_change(&weak, change));

        SortedListModel { core, inner_sub }
    }
}

/// Dispatch one inner [`ListChange`] to the proxy's core if it is still alive.
///
/// KEEP+EXCLUDE (mtcf/close, coverage): the `weak.upgrade()` **`None`** arm — the
/// proxy already dropped — is **structurally unreachable**. The closure that
/// calls this is registered on the inner model via the proxy's stored
/// `inner_sub` `Subscription`; dropping the proxy drops `inner_sub`, whose RAII
/// `Drop` **tombstones this very closure's registry entry** —
/// the inner registry's alive check skips a tombstoned entry before every call,
/// so the closure can only ever fire while the proxy — and therefore the core —
/// is still alive (`upgrade()` is always `Some`); once the proxy is gone the
/// closure never fires again (and is physically dropped at the inner registry's
/// next compaction). There is no input ordering in which `upgrade()` returns
/// `None` here. It is KEPT (not `unwrap`-panicked) as a belt-and-suspenders
/// guard against a future drop-order refactor. `#[coverage(off)]` (cfg-gated to
/// nightly coverage runs only, so 1.96 still builds) carves the unreachable
/// `None` branch out of the count at function granularity.
#[cfg_attr(coverage_nightly, coverage(off))]
fn dispatch_inner_change<M: ListModel>(weak: &Weak<SortedCore<M>>, change: &ListChange) {
    if let Some(core) = weak.upgrade() {
        core.handle_inner_change(change);
    }
}

impl<M: ListModel> ListModel for SortedListModel<M> {
    type Item = M::Item;

    /// The number of rows in the view — the indirection length, which equals
    /// `inner.len()` (the indirection is a permutation, not a filter; DD-40f).
    fn len_untracked(&self) -> usize {
        self.core.indirection.borrow().len()
    }

    /// The item at outer (sorted) position `outer`: look up the inner-index in
    /// the indirection (`None` for `outer >= len()`), then re-query the inner
    /// model. **The one mapping site** (DD6) — and the exact path W-40.2 reads
    /// through to observe the stable rendered order. The proxy holds no copy of
    /// the item (DD-40a).
    fn retain_item(&self, outer: usize) -> Option<crate::ItemRetention> {
        let index = *self.core.indirection.borrow().get(outer)?;
        self.core.inner.retain_item(index)
    }

    fn item_untracked(&self, outer: usize) -> Option<M::Item> {
        let inner_idx = *self.core.indirection.borrow().get(outer)?;
        self.core.inner.item_untracked(inner_idx)
    }

    // `is_empty()` is NOT overridden: the trait default `len() == 0` is correct
    // (an empty indirection ⇔ an empty inner model).
}

impl<M: ListModel> crate::ModelPublisher for SortedListModel<M> {
    type Change = crate::ListChange;

    fn notifier(&self) -> crate::Notifier<crate::ListChange> {
        self.core.notifier.clone()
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
    //! Unit coverage for the DD6 incremental change-translation handlers,
    //! scoped to single inner mutations through the production `VecModel`
    //! inner fixture. Each pins the translated OUTER change(s) via a
    //! captured-change buffer on the proxy AND the post-change `item()` sweep —
    //! the same band-aid-immune shape as the integration witnesses.

    use super::*;
    use crate::ModelChannels;
    use crate::VecModel;
    use std::cell::RefCell as StdRefCell;
    use std::rc::Rc;

    type Cmp = fn(&u32, &u32) -> Ordering;

    /// Subscribe a capture buffer to the proxy; returns `(buffer, Subscription)`.
    fn capture(
        s: &SortedListModel<VecModel<u32>>,
    ) -> (Rc<StdRefCell<Vec<ListChange>>>, Subscription) {
        let buf: Rc<StdRefCell<Vec<ListChange>>> = Rc::new(StdRefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let sub = s.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });
        (buf, sub)
    }

    /// Sweep the proxy's current contents through the real read surface.
    fn sweep(s: &SortedListModel<VecModel<u32>>) -> Vec<u32> {
        (0..s.len()).map(|o| s.item(o).unwrap()).collect()
    }

    #[test]
    fn initial_build_sorts_the_inner_rows() {
        let inner = VecModel::from(vec![3u32, 1, 2]);
        let asc: Cmp = |a, b| a.cmp(b);
        let s = SortedListModel::new(inner, asc);
        assert_eq!(s.len(), 3);
        assert_eq!(sweep(&s), vec![1, 2, 3]);
        assert_eq!(s.item(3), None, "item(len) is None");
    }

    #[test]
    fn inner_insert_lands_at_its_sorted_outer_position() {
        // sorted view = [1, 3]. Push 2 (inner index 2). It should land at outer
        // position 1, between 1 and 3.
        let inner = VecModel::from(vec![1u32, 3]);
        let asc: Cmp = |a, b| a.cmp(b);
        let s = SortedListModel::new(inner, asc);
        let (buf, _sub) = capture(&s);
        s.core.inner.push(2);
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Inserted { start: 1, len: 1 }],
            "the inserted row lands at its sorted outer position (1)"
        );
        assert_eq!(sweep(&s), vec![1, 2, 3]);
    }

    #[test]
    fn inner_insert_at_front_and_back() {
        let inner = VecModel::from(vec![5u32, 7]);
        let asc: Cmp = |a, b| a.cmp(b);
        let s = SortedListModel::new(inner, asc);
        let (buf, _sub) = capture(&s);
        s.core.inner.push(1); // smallest → outer 0
        s.core.inner.push(9); // largest → outer 3
        assert_eq!(
            *buf.borrow(),
            vec![
                ListChange::Inserted { start: 0, len: 1 },
                ListChange::Inserted { start: 3, len: 1 },
            ]
        );
        assert_eq!(sweep(&s), vec![1, 5, 7, 9]);
    }

    #[test]
    fn inner_remove_drops_the_sorted_outer_slot() {
        // sorted view = [1, 2, 3] from inner [3, 1, 2]. Remove inner index 0
        // (value 3) → outer position 2 vanishes.
        let inner = VecModel::from(vec![3u32, 1, 2]);
        let asc: Cmp = |a, b| a.cmp(b);
        let s = SortedListModel::new(inner, asc);
        let (buf, _sub) = capture(&s);
        s.core.inner.remove(0); // removes value 3 → was at outer position 2
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Removed { start: 2, len: 1 }],
        );
        assert_eq!(sweep(&s), vec![1, 2]);
    }

    #[test]
    fn inner_update_that_moves_emits_one_moved() {
        // inner [10, 20, 30] asc → sorted [10, 20, 30] (identity indirection).
        // Update inner index 0 from 10 to 99 → it must move from outer 0 to outer
        // 2 (the end). Owner contract (DD-40c revised): the content change is
        // announced explicitly FIRST as Updated { start: 0 } (the pre-move
        // position), THEN the reposition as Moved { from: 0, to: 2, len: 1 } — a
        // bare Moved would leave a positional-only consumer rendering stale
        // content. Never Removed+Inserted.
        let inner = VecModel::from(vec![10u32, 20, 30]);
        let asc: Cmp = |a, b| a.cmp(b);
        let s = SortedListModel::new(inner, asc);
        let (buf, _sub) = capture(&s);
        s.core.inner.update(0, 99);
        assert_eq!(
            *buf.borrow(),
            vec![
                ListChange::Updated { start: 0, len: 1 },
                ListChange::Moved {
                    from: 0,
                    to: 2,
                    len: 1
                }
            ],
            "an update that repositions a row announces the content change \
             (Updated at the pre-move position) THEN the Moved (not Removed+Inserted)"
        );
        assert_eq!(sweep(&s), vec![20, 30, 99]);
    }

    #[test]
    fn inner_update_that_does_not_move_emits_updated() {
        // inner [10, 20, 30] asc. Update inner index 1 from 20 to 25 → still
        // sorts between 10 and 30 → outer position unchanged (1) → Updated.
        let inner = VecModel::from(vec![10u32, 20, 30]);
        let asc: Cmp = |a, b| a.cmp(b);
        let s = SortedListModel::new(inner, asc);
        let (buf, _sub) = capture(&s);
        s.core.inner.update(1, 25);
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Updated { start: 1, len: 1 }],
            "an update that keeps the sort position emits Updated (not Moved)"
        );
        assert_eq!(sweep(&s), vec![10, 25, 30]);
    }

    #[test]
    fn inner_clear_then_repopulate_resets_then_inserts() {
        // `VecModel::clear` on a non-empty model emits inner `Removed { 0, n }`.
        // For the sorted proxy that drops every indirection entry: the vanished
        // outer positions are contiguous (0..3), so ONE outer `Removed` range is
        // published after the mutation (a scattered set would be a `Reset`).
        // Then a push emits one outer `Inserted`.
        let inner = VecModel::from(vec![3u32, 1, 2]);
        let asc: Cmp = |a, b| a.cmp(b);
        let s = SortedListModel::new(inner, asc);
        let (buf, _sub) = capture(&s);
        s.core.inner.clear(); // inner Removed { 0, 3 }
        assert_eq!(s.len(), 0, "all rows removed → empty view");
        s.core.inner.push(5); // inner Inserted { 0, 1 }
        assert_eq!(sweep(&s), vec![5]);
        // The clear removes all three outer slots as one range, then the push
        // inserts one at outer 0.
        assert_eq!(
            *buf.borrow(),
            vec![
                ListChange::Removed { start: 0, len: 3 },
                ListChange::Inserted { start: 0, len: 1 },
            ],
        );
    }

    #[test]
    fn equal_keys_insert_after_the_run() {
        // Comparator keys on the high byte only, so 0x50_00 .. 0x50_02 are all
        // "equal". Insert them in tag order; the low byte (tag) must render in
        // insertion order [0, 1, 2] (DD-40b stability).
        let inner = VecModel::from(vec![0x10_00u32]); // a smaller key
        let by_high: Cmp = |a, b| (a >> 8).cmp(&(b >> 8));
        let s = SortedListModel::new(inner, by_high);
        s.core.inner.push(0x50_00);
        s.core.inner.push(0x50_01);
        s.core.inner.push(0x50_02);
        // All three 0x50_xx share the key 0x50; they must appear in push order.
        assert_eq!(sweep(&s), vec![0x10_00, 0x50_00, 0x50_01, 0x50_02]);
    }
}
