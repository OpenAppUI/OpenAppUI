//! W-40.3 WITNESS (OWNER DECISION, DD-40c REVISED) — an inner `Updated` that
//! changes a row's sort position makes the `SortedListModel` emit
//! `Updated { start: from, len: 1 }` (the in-place content change, at the row's
//! pre-move outer position) FOLLOWED BY one
//! `ListChange::Moved { from, to, len: 1 }` (the reposition) — NEVER
//! `Removed`+`Inserted`, and never a BARE `Moved` (which is purely positional —
//! `docs/MODEL_VIEW.md` §3 — so a bare `Moved` would leave a positional-only
//! consumer rendering stale content). An inner `Updated` that leaves the row in a
//! legal position emits `Updated { start: outer_pos, len: 1 }` alone.
//!
//! WAVE-B OWNER DECISION: this supersedes the earlier "exactly one `Moved`"
//! wording — the owner requires the content change communicated explicitly
//! (`Updated` + `Moved`), never implicitly through a bare `Moved`.
//! Card: p5m-40 (docs/build/phase5.0-Model/p5m-40-sorted-list-model.md).
//! Registry: docs/build/phase5.0-Model/INDEX.md §8 item 8.
//!
//! # Band-aid-immune observable (AP#15) — a captured-change buffer on the proxy
//!
//! A real listener `subscribe`d to the `SortedListModel` through the genuine
//! `ListModel::subscribe` seam pushes every received `&ListChange` (by `Clone`)
//! into a shared `Rc<RefCell<Vec<ListChange>>>`. The witness then asserts the
//! buffer **element-wise** — the captured emitted-change kind through the real
//! listener path, not a return value:
//!
//!   - MOVE case: an inner `update` that repositions a row records **exactly one**
//!     `Moved { from, to, len: 1 }` with the asserted `from`/`to`.
//!   - NO-MOVE case: an inner `update` to a key that keeps the sort position
//!     records **exactly one** `Updated { start: outer_pos, len: 1 }`.
//!
//! And the post-update `item()` sweep confirms the indirection is left correctly
//! **sorted** after each case (the internal relocation kept it sorted — a raw
//! `Updated` that skipped the relocation would leave it mis-sorted, which the
//! sweep catches).
//!
//! # Wrong-fixes this catches
//!
//!   - **Two-change `Removed`+`Inserted` outer emit** (the SUPERSEDED DD-40c
//!     wording): the buffer holds two changes, not one `Moved` → the exact
//!     `[Moved{..}]` element-wise assertion fails → RED.
//!   - **Raw `Updated` that does not relocate** (leaves the indirection
//!     mis-sorted): on the move case the buffer holds `Updated`, not `Moved`
//!     (fails the kind assertion) AND the post-update sweep is no longer sorted
//!     (fails the sorted-order assertion) → RED.
//!   - **Correct OWNER-LOCKED wiring** (remove-old + binary-search-insert-at-new
//!     internally; emit one `Moved` when `from != to`, else `Updated`): GREEN.
//!
//! is_red = true (conceptual) — GREEN against the OWNER-LOCKED single-`Moved`
//! emit with an internally-resorted indirection; RED under a `Removed`+`Inserted`
//! outer emit or a raw non-relocating `Updated`.
//!
//! # Greening mechanism (traced end-to-end to the observable)
//!
//! On an inner `Updated { start, len }`, the proxy's handler finds the row's
//! current outer position (`from`), removes that indirection entry, then
//! `binary_search_by`-inserts the same inner-index at its new stable position
//! (`to`) — keeping the indirection sorted (the INTERNAL relocation mechanism).
//! It then emits, through the proxy's own registry, exactly one
//! `Moved { from, to, len: 1 }` when `from != to`, or `Updated { start: from,
//! len: 1 }` when `from == to`. The subscribed listener captures that single
//! change synchronously before `update` returns.
//!
//! # How the witness fires REAL inner mutations
//!
//! Same seam as W-40.1/W-40.2: the inner `VecModel<u32>` is held behind a shared
//! `SharedVec` handle; the witness keeps one handle and gives the proxy a
//! `clone()`. An `update` through the witness's handle fires the real inner
//! `Updated` into the proxy's registered listener — the production path, no
//! test-only hook on `SortedListModel`.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, SortedListModel, Subscription, VecModel};

/// A thin shared handle over a `VecModel<u32>`: `Rc<VecModel<u32>>` with a
/// delegating `ListModel` impl. Cloning yields another handle to the SAME
/// `VecModel`, so a mutation through one handle reaches a listener registered
/// through another.
#[derive(Clone)]
struct SharedVec(Rc<VecModel<u32>>);

impl SharedVec {
    fn from(items: Vec<u32>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
    }
    fn update(&self, index: usize, value: u32) {
        self.0.update(index, value);
    }
}

impl ListModel for SharedVec {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedVec {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

/// Subscribe a capture buffer to the proxy; returns `(buffer, Subscription)`.
fn capture(s: &SortedListModel<SharedVec>) -> (Rc<RefCell<Vec<ListChange>>>, Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = s.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

/// Sweep the proxy's rendered order through the real `item()` mapping site.
fn sweep(s: &SortedListModel<SharedVec>) -> Vec<u32> {
    (0..s.len()).map(|o| s.item(o).unwrap()).collect()
}

#[test]
fn inner_update_that_repositions_emits_exactly_one_moved() {
    // inner [10, 20, 30] ascending → sorted view [10, 20, 30] (identity
    // indirection: inner index i is at outer position i).
    let inner = SharedVec::from(vec![10, 20, 30]);
    let driver = inner.clone();
    let asc = |a: &u32, b: &u32| -> Ordering { a.cmp(b) };
    let sorted: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);

    assert_eq!(sweep(&sorted), vec![10, 20, 30], "initial sorted view");

    let (buf, _sub) = capture(&sorted);

    // Update inner index 0 (value 10, at outer position 0) to 99. 99 is now the
    // largest, so the row must move from outer position 0 to outer position 2
    // (the end). The OWNER-LOCKED emit is EXACTLY ONE Moved { from: 0, to: 2,
    // len: 1 } — never Removed+Inserted.
    driver.update(0, 99);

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
        "an inner Updated that repositions a row announces the content change \
         explicitly as Updated {{ start: pre-move outer, len: 1 }} THEN the \
         Moved {{ from, to, len: 1 }} (OWNER DECISION, DD-40c revised) — NOT a bare \
         Moved (which is purely positional and would leave content stale), NOT \
         Removed+Inserted"
    );

    // The post-update sweep proves the internal relocation kept the indirection
    // SORTED — a raw non-relocating `Updated` would leave [99, 20, 30] mis-sorted.
    assert_eq!(
        sweep(&sorted),
        vec![20, 30, 99],
        "the relocated row lands at its new sorted position; the indirection stays sorted"
    );
}

#[test]
fn inner_update_that_does_not_reposition_emits_updated_not_moved() {
    // inner [10, 20, 30] ascending → sorted [10, 20, 30]. Update inner index 1
    // (value 20, at outer position 1) to 25 — still sorts between 10 and 30, so
    // the outer position is UNCHANGED (1). The emit is Updated { start: 1,
    // len: 1 }, never Moved.
    let inner = SharedVec::from(vec![10, 20, 30]);
    let driver = inner.clone();
    let asc = |a: &u32, b: &u32| -> Ordering { a.cmp(b) };
    let sorted: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);

    let (buf, _sub) = capture(&sorted);

    driver.update(1, 25);

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Updated { start: 1, len: 1 }],
        "an inner Updated that keeps the sort position emits EXACTLY ONE \
         Updated {{ start: outer_pos, len: 1 }} (OWNER-LOCKED) — NOT Moved, NOT \
         Removed+Inserted"
    );
    assert_eq!(
        sweep(&sorted),
        vec![10, 25, 30],
        "the in-place value updated at the same sorted position; the indirection stays sorted"
    );
}

#[test]
fn inner_update_moving_to_the_front_emits_moved_from_high_to_zero() {
    // A second move case in the opposite direction: update the LAST row to the
    // smallest key so it moves to outer position 0. Pins the `from`/`to`
    // direction-agnostically (a Removed+Inserted band-aid still emits two changes
    // here; a raw Updated still leaves it mis-sorted).
    let inner = SharedVec::from(vec![10, 20, 30]);
    let driver = inner.clone();
    let asc = |a: &u32, b: &u32| -> Ordering { a.cmp(b) };
    let sorted: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);

    assert_eq!(sweep(&sorted), vec![10, 20, 30]);

    let (buf, _sub) = capture(&sorted);

    // inner index 2 (value 30, at outer position 2) → 1 (now the smallest) →
    // moves to outer position 0.
    driver.update(2, 1);

    assert_eq!(
        *buf.borrow(),
        vec![
            ListChange::Updated { start: 2, len: 1 },
            ListChange::Moved {
                from: 2,
                to: 0,
                len: 1
            }
        ],
        "a high→low reposition announces Updated {{ start: 2 }} THEN \
         Moved {{ from: 2, to: 0, len: 1 }}"
    );
    assert_eq!(
        sweep(&sorted),
        vec![1, 10, 20],
        "the row relocated to the front; the indirection stays sorted"
    );
}
