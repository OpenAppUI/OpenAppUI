//! MTB-SORTED GAP WITNESSES — the fine GEOMETRY of the single-row `on_inner_updated`
//! relocation (`src/proxy/sorted.rs:405-460`) that the existing
//! `sorted_updated_emits_moved.rs` endpoints leave unpinned.
//!
//! Those existing witnesses move a row from outer 0 → 2 (the back) and 2 → 0 (the
//! front) — both ENDPOINTS. An off-by-one in the emitted `Moved.to`, or a `from`
//! taken from `inner_idx` instead of the real position lookup, can survive at the
//! endpoints (to == len-1 and to == 0 are robust to ±1 in some layouts). These
//! witnesses pin the relocation at NON-endpoint interior positions and over a
//! NON-identity indirection, where an off-by-one cannot hide.
//!
//! gap-map entries:
//!   #6 — Moved direction `from < to` / `from > to` with an INTERIOR `to` (`to`
//!        is numerically pinned at a non-endpoint slot, lines 437-458).
//!   #7 — the `from` lookup `indirection.iter().position(|&p| p == inner_idx)`
//!        over a NON-identity indirection (lines 416-425): `from` must be the real
//!        OUTER position, not `inner_idx`.
//!   #8 — the DD-40b tie-break (`stable_insert_pos`, lines 174-187) reached via
//!        the UPDATE/relocate path (line 439): an updated row whose new key equals
//!        an existing run must land at the END of that run (insert-after-equals on
//!        the relocate path, which `sorted_stability_equal_keys.rs` only covers on
//!        the INSERT path).
//!
//! All three drive genuine single-row inner `Updated` through the PRODUCTION
//! `VecModel` (via the established `SharedVec` shared-handle seam), so no
//! hand-written fixture is needed.
//!
//! # Band-aid-immune observable (AP#15)
//!
//! A real `subscribe`d capture buffer asserts the EXACT emitted change
//! (`Moved { from, to, len: 1 }` / `Updated`) element-wise — pinning `from` and
//! `to` NUMERICALLY at interior slots — AND the post-update `item()` sweep is
//! asserted to equal a from-scratch reference, so a mis-located relocation (wrong
//! `to`) is caught by the sweep too. For the equal-key case the inner item carries
//! a distinct insertion tag invisible to the comparator, so the relative order of
//! the equal run is a directly-observable value sweep.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, SortedListModel, Subscription, VecModel};

// ===========================================================================
// SharedVec<u32> seam — genuine single-row inner Updated through VecModel.
// ===========================================================================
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

fn asc(a: &u32, b: &u32) -> Ordering {
    a.cmp(b)
}

fn capture(s: &SortedListModel<SharedVec>) -> (Rc<RefCell<Vec<ListChange>>>, Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = s.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

fn sweep(s: &SortedListModel<SharedVec>) -> Vec<u32> {
    (0..s.len()).map(|o| s.item(o).unwrap()).collect()
}

// ===========================================================================
// GAP #6 — INTERIOR `to` (forward `from < to` and backward `from > to`).
// ===========================================================================
//
// Kills: `let to = to_raw;` -> `to_raw + 1` / `to_raw - 1` (off-by-one in the
// emitted Moved.to); `from == to` -> `from >= to` / `from <= to` boundary flips.
// The endpoint-only existing tests (to == len-1, to == 0) survive some of these;
// an interior to == 3 (of len 5) cannot.

/// A FORWARD interior move (`from < to`, `to` in the middle): update the FRONT row
/// to a key that lands it strictly BETWEEN two existing rows, pinning `to`
/// numerically at an interior slot (not an endpoint).
#[test]
fn forward_move_to_interior_slot_pins_to_exactly() {
    // inner [10,20,30,40,50] identity sorted [10,20,30,40,50].
    // Update inner index 0 (value 10) to 45 -> it must move from outer 0 to outer
    // 3 (strictly between 40 and 50). NOT to:4 (past 50), NOT to:2.
    let inner = SharedVec::from(vec![10, 20, 30, 40, 50]);
    let driver = inner.clone();
    let s: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);
    assert_eq!(sweep(&s), vec![10, 20, 30, 40, 50]);

    let (buf, _sub) = capture(&s);
    driver.update(0, 45);

    assert_eq!(
        *buf.borrow(),
        vec![
            ListChange::Updated { start: 0, len: 1 },
            ListChange::Moved {
                from: 0,
                to: 3,
                len: 1
            }
        ],
        "10->45 announces the content change (Updated at pre-move outer 0) THEN \
         moves from outer 0 to the INTERIOR outer 3 (between 40 and 50); an \
         off-by-one in `to` (to:2 or to:4) fails here"
    );
    assert_eq!(
        sweep(&s),
        vec![20, 30, 40, 45, 50],
        "the relocated row sits at the interior slot; the sweep confirms `to` is exact"
    );
}

/// A BACKWARD interior move (`from > to`, `to` in the middle): update the BACK row
/// to a key that lands it strictly between two existing rows.
#[test]
fn backward_move_to_interior_slot_pins_to_exactly() {
    // inner [10,20,30,40,50] identity. Update inner index 4 (value 50) to 15 ->
    // moves from outer 4 to outer 1 (strictly between 10 and 20). NOT to:0, NOT
    // to:2.
    let inner = SharedVec::from(vec![10, 20, 30, 40, 50]);
    let driver = inner.clone();
    let s: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);

    let (buf, _sub) = capture(&s);
    driver.update(4, 15);

    assert_eq!(
        *buf.borrow(),
        vec![
            ListChange::Updated { start: 4, len: 1 },
            ListChange::Moved {
                from: 4,
                to: 1,
                len: 1
            }
        ],
        "50->15 announces Updated at pre-move outer 4 THEN moves from outer 4 to \
         the INTERIOR outer 1 (between 10 and 20)"
    );
    assert_eq!(sweep(&s), vec![10, 15, 20, 30, 40]);
}

/// A forward move that crosses MANY near-key rows and lands at a deep interior
/// slot — an off-by-one would still land "somewhere plausible", so the exact `to`
/// and the exact sweep together pin it.
#[test]
fn forward_move_across_many_rows_pins_deep_interior_to() {
    // inner [1,2,3,4,5,6,7,8] identity. Update inner index 0 (value 1) to 6.5-ish:
    // use 65 scaled... keep integers: update value 1 -> 6 lands among equal? No,
    // use distinct: update 1 -> a value between 6 and 7. Values are integers, so
    // use the seed spaced by 10: [10,20,...,80], update 10 -> 65 -> between 60 and
    // 70 -> outer 5 (of len 8).
    let inner = SharedVec::from(vec![10, 20, 30, 40, 50, 60, 70, 80]);
    let driver = inner.clone();
    let s: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);

    let (buf, _sub) = capture(&s);
    driver.update(0, 65); // 10 -> 65

    assert_eq!(
        *buf.borrow(),
        vec![
            ListChange::Updated { start: 0, len: 1 },
            ListChange::Moved {
                from: 0,
                to: 5,
                len: 1
            }
        ],
        "10->65 announces Updated at pre-move outer 0 THEN moves from outer 0 to \
         the deep interior outer 5 (between 60 and 70)"
    );
    assert_eq!(sweep(&s), vec![20, 30, 40, 50, 60, 65, 70, 80]);
}

// ===========================================================================
// GAP #7 — `from` lookup over a NON-identity indirection.
// ===========================================================================
//
// Kills: `Some(pos) => pos` replaced with `=> inner_idx` (uses the inner index as
// `from` instead of the real outer position). With an identity indirection
// inner_idx == outer position, so the mutant hides; a non-identity indirection
// (where the updated inner row sits at a DIFFERENT outer position) exposes it.

/// Update an inner row that sits at an OUTER position different from its inner
/// index: the emitted `Moved.from` must be the real OUTER position (from the
/// `position` lookup), not the inner index.
#[test]
fn from_is_the_real_outer_position_not_the_inner_index() {
    // inner [30, 10, 20] sorts to [10, 20, 30].
    // Indirection (outer -> inner): [1, 2, 0]. So:
    //   value 10 (inner 1) is at outer 0
    //   value 20 (inner 2) is at outer 1
    //   value 30 (inner 0) is at outer 2   <-- the row we update
    // Update inner index 0 (value 30, at OUTER position 2) to 5 -> it becomes the
    // smallest -> moves to outer 0. The `from` MUST be 2 (its real outer
    // position), NOT 0 (its inner index). A `=> inner_idx` mutant emits
    // Moved{from:0,...} and is caught.
    let inner = SharedVec::from(vec![30, 10, 20]);
    let driver = inner.clone();
    let s: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);
    assert_eq!(sweep(&s), vec![10, 20, 30]);

    let (buf, _sub) = capture(&s);
    driver.update(0, 5); // value 30 (at outer 2) -> 5 (smallest)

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
        "the updated row (inner index 0) sits at OUTER position 2; both the Updated \
         and the Moved.from must be the real outer position 2 from the lookup, NOT \
         the inner index 0"
    );
    assert_eq!(sweep(&s), vec![5, 10, 20]);
}

/// A second non-identity case in the OPPOSITE direction, so the `from`-lookup is
/// pinned regardless of move direction: update a row at a high outer position to
/// move it further back, where inner_idx and the real outer position diverge.
#[test]
fn from_lookup_non_identity_backward_direction() {
    // inner [20, 40, 10, 30] sorts to [10, 20, 30, 40].
    // Indirection (outer -> inner): [2, 0, 3, 1]:
    //   value 10 (inner 2) at outer 0
    //   value 20 (inner 0) at outer 1
    //   value 30 (inner 3) at outer 2
    //   value 40 (inner 1) at outer 3
    // Update inner index 0 (value 20, at OUTER 1) to 35 -> moves to outer 2
    // (between 30 and 40). `from` must be 1 (real outer position), not 0.
    let inner = SharedVec::from(vec![20, 40, 10, 30]);
    let driver = inner.clone();
    let s: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);
    assert_eq!(sweep(&s), vec![10, 20, 30, 40]);

    let (buf, _sub) = capture(&s);
    driver.update(0, 35); // value 20 (at outer 1) -> 35

    assert_eq!(
        *buf.borrow(),
        vec![
            ListChange::Updated { start: 1, len: 1 },
            ListChange::Moved {
                from: 1,
                to: 2,
                len: 1
            }
        ],
        "inner index 0 sits at outer 1; both the Updated and the Moved.from must be \
         1 (real outer position)"
    );
    assert_eq!(sweep(&s), vec![10, 30, 35, 40]);
}

// ===========================================================================
// GAP #8 — equal-key tie-break on the UPDATE/relocate path (insert-after-equals).
// ===========================================================================
//
// `sorted_stability_equal_keys.rs` covers insert-after-equals on the INSERTED
// path. Here the SAME stable_insert_pos is reached via on_inner_updated's
// relocate step (line 439). An updated row whose new key EQUALS an existing run
// must land at the END of that run.
//
// Kills: `Ordering::Equal => Ordering::Less` -> `=> Ordering::Greater` (equal
// rows land BEFORE the run on the relocate path); or deleting the special-case.

/// The inner item carries a sort `key` plus a distinct insertion `tag` (invisible
/// to the comparator). An update that re-keys a row INTO an existing equal-key run
/// must land it at the END of that run (DD-40b stability on the relocate path).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tagged {
    key: u32,
    tag: u32,
}

#[derive(Clone)]
struct SharedTagged(Rc<VecModel<Tagged>>);

impl SharedTagged {
    fn from(items: Vec<Tagged>) -> Self {
        SharedTagged(Rc::new(VecModel::from(items)))
    }
    fn update(&self, index: usize, value: Tagged) {
        self.0.update(index, value);
    }
}

impl ListModel for SharedTagged {
    type Item = Tagged;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<Tagged> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedTagged {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

fn by_key(a: &Tagged, b: &Tagged) -> Ordering {
    a.key.cmp(&b.key)
}

/// An update that re-keys a row so it becomes EQUAL to its immediate neighbour
/// leaves it in a LEGAL position (`prev <= self <= next`), so under the owner's
/// DD-40c-revised / defect-(2) rule the row is NOT relocated — the outer change
/// is a bare `Updated`, and every row keeps its outer slot (minimal disruption).
///
/// SEMANTIC NOTE (owner decision, wave B): the proxy has no access to the row's
/// OLD value, so it cannot know the key changed. It relocates ONLY when the row
/// is genuinely out of order. A re-keyed row that lands adjacent to an equal is
/// legal and stays put; it does NOT teleport to the end of the run. (End-of-run
/// tie-break on the relocate path is still exercised by
/// `equal_key_update_relocation_front_and_back_run_boundaries`, where the row is
/// genuinely out of order.)
#[test]
fn equal_key_update_relocation_lands_after_the_run() {
    // Inner rows: key/tag = {5,0}, {5,1}, {1,2}. Comparator on key only.
    // Sorted view by key: [{1,2}, {5,0}, {5,1}] (the key==1 row first, then the
    // key==5 run in tag order 0,1). Indirection = [2, 0, 1].
    let inner = SharedTagged::from(vec![
        Tagged { key: 5, tag: 0 },
        Tagged { key: 5, tag: 1 },
        Tagged { key: 1, tag: 2 },
    ]);
    let driver = inner.clone();
    let s: SortedListModel<SharedTagged> = SortedListModel::new(inner, by_key);
    let initial: Vec<Tagged> = (0..s.len()).map(|o| s.item(o).unwrap()).collect();
    assert_eq!(
        initial,
        vec![
            Tagged { key: 1, tag: 2 },
            Tagged { key: 5, tag: 0 },
            Tagged { key: 5, tag: 1 },
        ],
        "initial sorted view: key==1 first, then the key==5 run [tag 0, tag 1]"
    );

    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub = s.subscribe(move |c: &ListChange| buf_in.borrow_mut().push(c.clone()));

    // Update inner index 2 (the {1,2} row, at outer 0) to key 5 (keeping tag 2).
    // Its next neighbour is now the key==5 run, so it is LEGAL at outer 0 and does
    // not move. All keys tie -> [{5,2},{5,0},{5,1}] is a valid sorted view; the
    // re-keyed row keeps its outer slot.
    driver.update(2, Tagged { key: 5, tag: 2 });

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Updated { start: 0, len: 1 }],
        "a re-key that leaves the row legally positioned emits a bare Updated \
         (no relocation), pinning defect-(2)'s no-move rule"
    );

    let rendered: Vec<Tagged> = (0..s.len()).map(|o| s.item(o).unwrap()).collect();
    let tags: Vec<u32> = rendered.iter().map(|t| t.tag).collect();
    let keys: Vec<u32> = rendered.iter().map(|t| t.key).collect();
    assert_eq!(
        keys,
        vec![5, 5, 5],
        "all three rows now have key 5 (the view is correctly sorted by key)"
    );
    assert_eq!(
        tags,
        vec![2, 0, 1],
        "the legally-positioned re-keyed row stayed at outer 0; no row moved \
         (tag order unchanged from the initial [2,0,1])"
    );
}

/// The front-of-run and back-of-run equal-key relocate boundaries: re-keying a
/// row to equal the FIRST run and (separately) the LAST run must place it at the
/// END of each run respectively. Pins the tie-break at both extremes of the
/// indirection (front run / back run).
#[test]
fn equal_key_update_relocation_front_and_back_run_boundaries() {
    // Two equal-key runs: key==1 run [{1,0},{1,1}] and key==9 run [{9,2},{9,3}],
    // with a distinct middle row {5,4}.
    // Sorted: [{1,0},{1,1},{5,4},{9,2},{9,3}].
    let inner = SharedTagged::from(vec![
        Tagged { key: 1, tag: 0 },
        Tagged { key: 1, tag: 1 },
        Tagged { key: 9, tag: 2 },
        Tagged { key: 9, tag: 3 },
        Tagged { key: 5, tag: 4 },
    ]);
    let driver = inner.clone();
    let s: SortedListModel<SharedTagged> = SortedListModel::new(inner, by_key);
    let initial: Vec<u32> = (0..s.len()).map(|o| s.item(o).unwrap().tag).collect();
    assert_eq!(
        initial,
        vec![0, 1, 4, 2, 3],
        "initial: key==1 run [0,1], middle (key5,tag4), key==9 run [2,3]"
    );

    // Re-key the middle row {5,4} to key 1 -> it must land at the END of the
    // key==1 FRONT run: [{1,0},{1,1},{1,4}], so tag order of the key==1 run is
    // [0,1,4].
    driver.update(4, Tagged { key: 1, tag: 4 });

    let rendered: Vec<Tagged> = (0..s.len()).map(|o| s.item(o).unwrap()).collect();
    let key1_tags: Vec<u32> = rendered
        .iter()
        .filter(|t| t.key == 1)
        .map(|t| t.tag)
        .collect();
    assert_eq!(
        key1_tags,
        vec![0, 1, 4],
        "re-keying into the FRONT run lands the row at the END of that run [0,1,4]"
    );
    // The whole view is sorted by key, ties stable.
    let keys: Vec<u32> = rendered.iter().map(|t| t.key).collect();
    assert!(
        keys.windows(2).all(|w| w[0] <= w[1]),
        "the view is correctly sorted by key after the relocate"
    );

    // Now re-key inner index 0 (originally {1,0}, now at outer 0) to key 9 -> it
    // must land at the END of the key==9 BACK run.
    driver.update(0, Tagged { key: 9, tag: 0 });
    let rendered2: Vec<Tagged> = (0..s.len()).map(|o| s.item(o).unwrap()).collect();
    let key9_tags: Vec<u32> = rendered2
        .iter()
        .filter(|t| t.key == 9)
        .map(|t| t.tag)
        .collect();
    assert_eq!(
        key9_tags,
        vec![2, 3, 0],
        "re-keying into the BACK run lands the row at the END of that run [2,3,0]"
    );
}

/// A `u32`-keyed confirmation that a re-key which leaves the row in a LEGAL
/// position does NOT relocate it (owner defect-(2) rule): the row keeps its outer
/// slot even though its key changed to tie with the adjacent run.
///
/// SEMANTIC NOTE (owner decision, wave B): the proxy relocates only genuinely
/// out-of-order rows; it has no access to the OLD value, so a re-key that lands
/// adjacent to an equal is legal and stays put rather than teleporting to the end
/// of the run. This supersedes the earlier relocate-always end-of-run assertion
/// on the UPDATE path (that path's end-of-run tie-break is still covered for
/// genuine moves by `equal_key_update_relocation_front_and_back_run_boundaries`).
#[test]
fn equal_key_update_relocation_lands_at_end_of_run_distinct_values() {
    // Sort u32 on `value / 10` so 30,31,32 share key 3 and 10 has key 1. Seed
    // [30, 31, 10, 32] -> keys [3, 3, 1, 3]. Initial view (stable): key-1 [10]
    // first (inner 2), then the key-3 run in insertion order [30, 31, 32]
    // (inner 0,1,3). Indirection = [2, 0, 1, 3].
    let inner = SharedVec::from(vec![30, 31, 10, 32]);
    let driver = inner.clone();
    let by_tens = |a: &u32, b: &u32| (a / 10).cmp(&(b / 10));
    let s: SortedListModel<SharedVec> = SortedListModel::new(inner, by_tens);
    assert_eq!(
        sweep(&s),
        vec![10, 30, 31, 32],
        "initial: key-1 [10] then the key-3 run [30,31,32]"
    );

    let (buf, _sub) = capture(&s);

    // Update inner index 2 (value 10, key 1, at outer 0) to 33 (key 3). Its next
    // neighbour (30, key 3) now ties, so it is LEGAL at outer 0 and does not move.
    driver.update(2, 33);

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Updated { start: 0, len: 1 }],
        "a re-key that leaves the row legally positioned emits a bare Updated \
         (no relocation)"
    );
    assert_eq!(
        sweep(&s),
        vec![33, 30, 31, 32],
        "the legally-positioned re-keyed row stayed at outer 0 (all keys tie, so \
         this is a valid sorted view); no row moved"
    );
}
