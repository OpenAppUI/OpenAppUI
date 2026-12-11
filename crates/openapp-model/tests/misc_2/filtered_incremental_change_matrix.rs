//! FILTERED incremental change-translation MATRIX — band-aid-immune witnesses
//! for the `FilteredCore` handler arms the existing inline unit tests (all
//! `len == 1`, `VecModel`-backed) cannot reach.
//!
//! Subsystem: `filtered` (model-testing Stage-B). These witnesses target the
//! `FilteredCore::{handle_inner_change, on_inner_inserted, on_inner_removed,
//! on_inner_updated, on_inner_reset}` + `flip_predicate` paths that no current
//! test pins, each KILLING a named mutant.
//!
//! # Why a custom emit-seam fixture (not `VecModel`)
//!
//! `VecModel` only ever emits `len == 1` `Inserted`/`Updated`, never a `Moved`,
//! and never a genuine `Reset` through the listener dispatch (its `clear` emits
//! `Removed{0,n}`). To drive a *real* multi-row `Inserted{start,len>1}`, a
//! multi-row `Removed`, a multi-row `Updated`, a listener-dispatched `Reset`,
//! and a `Moved`, the witness backs the Filtered proxy with a hand-written
//! [`EmitList`] — a `Vec<i32>` plus the production `ListSubstrate` (the same
//! `#[doc(hidden)]` test seam `mapped_chained_translate_changes.rs` and
//! `proxy_subscription_drop_unsubscribes.rs` use). `EmitList` mutates its
//! backing OUT-OF-BAND and then `emit`s the exact `ListChange` through the real
//! `Notifier::notify` body, so the Filtered proxy receives — and translates —
//! the genuine change on the genuine dispatch path. This is a legitimate custom
//! `ListModel` backing (`MODEL_VIEW.md:36`), with no test-only hook on the
//! Filtered proxy itself.
//!
//! # The two band-aid-immune observables (AP#15), shared by every witness
//!
//!   1. **A real captured-change buffer** on the OUTER (filtered) proxy — every
//!      delivered `&ListChange` cloned into an `Rc<RefCell<Vec<ListChange>>>`,
//!      asserted element-wise (`== [..]`). A stub that emits nothing / the wrong
//!      variant / the wrong `{start,len}` / a duplicate fails the exact equality.
//!   2. **A post-change `item()` sweep** of the proxy's real read surface,
//!      asserted against the independently-computed `filter(reference)` ground
//!      truth (the actual stored values the rebuilt/patched kept-index map now
//!      exposes). A correct emit with a corrupted kept map fails HERE.
//!
//! Neither is a bare bool / return value / proxy flag.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{
    FilteredListModel, ListChange, ListModel, Notifier, SortedListModel, Subscription, VecModel,
};

// ===========================================================================
// FIXTURE: EmitList — a Vec<i32> backing + the production ListSubstrate, with
// an out-of-band emit seam to drive ANY ListChange (incl. Moved / Reset).
// ===========================================================================

/// A hand-written `ListModel<Item = i32>`: a `Vec<i32>` backing plus the real
/// p5m-01 [`ListSubstrate`]. Each driver method mutates the backing to the
/// post-change state, then `emit`s the exact `ListChange` through the genuine
/// `Notifier::notify` body — so a proxy subscribed to it receives the real
/// change on the real dispatch path. Held behind an `Rc` (cloneable handle) so
/// the witness keeps a driver handle while the proxy owns another.
struct EmitListInner {
    rows: RefCell<Vec<i32>>,
    notifier: Notifier<ListChange>,
}

#[derive(Clone)]
struct EmitList(Rc<EmitListInner>);

impl EmitList {
    fn from(items: Vec<i32>) -> Self {
        EmitList(Rc::new(EmitListInner {
            rows: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }))
    }

    /// Splice `values` in at inner `start`, then emit one
    /// `Inserted { start, len: values.len() }`.
    fn insert_run(&self, start: usize, values: &[i32]) {
        {
            let mut rows = self.0.rows.borrow_mut();
            for (k, v) in values.iter().enumerate() {
                rows.insert(start + k, *v);
            }
        }
        self.0.notifier.notify(&ListChange::Inserted {
            start,
            len: values.len(),
        });
    }

    /// Drain inner `[start, start+len)`, then emit one `Removed { start, len }`.
    fn remove_run(&self, start: usize, len: usize) {
        self.0.rows.borrow_mut().drain(start..start + len);
        self.0.notifier.notify(&ListChange::Removed { start, len });
    }

    /// Overwrite inner `[start, start+values.len())` in place, then emit one
    /// `Updated { start, len: values.len() }`.
    fn update_run(&self, start: usize, values: &[i32]) {
        {
            let mut rows = self.0.rows.borrow_mut();
            for (k, v) in values.iter().enumerate() {
                rows[start + k] = *v;
            }
        }
        self.0.notifier.notify(&ListChange::Updated {
            start,
            len: values.len(),
        });
    }

    /// Reposition the row at `from` to `to` in the backing, then emit one
    /// `Moved { from, to, len: 1 }` (the `len == 1` shape `SortedListModel`
    /// emits). The backing is kept faithful so a post-`Moved` `item()` sweep is
    /// consistent.
    fn move_one(&self, from: usize, to: usize) {
        {
            let mut rows = self.0.rows.borrow_mut();
            let v = rows.remove(from);
            rows.insert(to, v);
        }
        self.0
            .notifier
            .notify(&ListChange::Moved { from, to, len: 1 });
    }

    /// Replace the WHOLE backing out-of-band, then emit one `Reset` — the
    /// genuine listener-dispatched `Reset` (distinct from `flip_predicate`'s
    /// direct rebuild+notify).
    fn reset_to(&self, new_rows: Vec<i32>) {
        *self.0.rows.borrow_mut() = new_rows;
        self.0.notifier.notify(&ListChange::Reset);
    }

    /// The live backing, as a plain `Vec<i32>` — for the independent ground truth.
    fn snapshot(&self) -> Vec<i32> {
        self.0.rows.borrow().clone()
    }
}

impl ListModel for EmitList {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.rows.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.rows.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for EmitList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier.clone()
    }
}

/// The predicate type (non-capturing fn-ptr; `Copy`/`Clone`/`'static`).
type Pred = fn(&i32) -> bool;

/// Subscribe a capture buffer to a Filtered-over-EmitList proxy.
fn capture_emit(
    f: &FilteredListModel<EmitList, Pred>,
) -> (Rc<RefCell<Vec<ListChange>>>, Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = f.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

/// Sweep the Filtered-over-EmitList proxy's real read surface.
fn sweep_emit(f: &FilteredListModel<EmitList, Pred>) -> Vec<i32> {
    (0..f.len()).map(|o| f.item(o).unwrap()).collect()
}

/// The independent ground truth: keep `pred`-passers of `inner`, in inner order.
fn ref_keep(inner: &[i32], pred: Pred) -> Vec<i32> {
    inner.iter().copied().filter(pred).collect()
}

const GT5: Pred = |x: &i32| *x > 5;

// ===========================================================================
// GAP 3 — on_inner_inserted: multi-row Inserted (len > 1) with a MIX of
//         passers and non-passers → emit Inserted{len: passer_count} NOT len.
// Kills: `len: passer_count` -> `len: len`; dropped predicate test in the loop.
// ===========================================================================

#[test]
fn multi_row_insert_emits_passer_count_not_len_mixed() {
    // Inner [10, 30] (both pass > 5). Insert a 3-wide run [3, 20, 4] at inner
    // index 1 → only 20 passes. The single passer lands at outer position 1.
    let inner = EmitList::from(vec![10, 30]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    assert_eq!(sweep_emit(&f), vec![10, 30], "seed kept = [10, 30]");

    let (buf, _sub) = capture_emit(&f);
    driver.insert_run(1, &[3, 20, 4]); // backing -> [10, 3, 20, 4, 30]

    // The emitted Inserted carries len == 1 (the ONE passer), NOT len == 3.
    // A `len: len` mutant emits Inserted{start:1,len:3} and fails here.
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 1, len: 1 }],
        "a 3-wide insert with one passer emits Inserted{{start, len: 1}} (passer_count), not len:3"
    );
    let expected = ref_keep(&driver.snapshot(), GT5);
    assert_eq!(expected, vec![10, 20, 30]);
    assert_eq!(
        sweep_emit(&f),
        expected,
        "the kept map spliced only the passer; the sweep is the new filtered ground truth"
    );
}

#[test]
fn multi_row_insert_all_pass_emits_full_len_contiguous_run() {
    // Inner [10, 30] (both pass). Insert [21, 22, 23] at inner index 1 — ALL
    // pass → emit Inserted{start: 1, len: 3} (passer_count == len).
    let inner = EmitList::from(vec![10, 30]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    let (buf, _sub) = capture_emit(&f);
    driver.insert_run(1, &[21, 22, 23]); // backing -> [10, 21, 22, 23, 30]

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 1, len: 3 }],
        "a 3-wide all-passing insert emits ONE contiguous Inserted{{start:1, len:3}}"
    );
    let expected = ref_keep(&driver.snapshot(), GT5);
    assert_eq!(expected, vec![10, 21, 22, 23, 30]);
    assert_eq!(sweep_emit(&f), expected);
}

#[test]
fn multi_row_insert_zero_pass_emits_nothing_but_shifts_kept() {
    // Inner [10, 30] (both pass). Insert [1, 2, 3] at inner index 1 — ZERO pass
    // → the `passers.is_empty()` early-return fires for len > 1: NO outer emit,
    // but the kept entry for 30 must still shift its inner-idx from 1 to 4.
    let inner = EmitList::from(vec![10, 30]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    let (buf, _sub) = capture_emit(&f);
    driver.insert_run(1, &[1, 2, 3]); // backing -> [10, 1, 2, 3, 30]

    assert!(
        buf.borrow().is_empty(),
        "a 3-wide all-dropped insert emits nothing (passers.is_empty early-return, len>1)"
    );
    let expected = ref_keep(&driver.snapshot(), GT5);
    assert_eq!(expected, vec![10, 30]);
    assert_eq!(
        sweep_emit(&f),
        expected,
        "the kept inner-idx for 30 shifted up by 3 (1 -> 4); item(1) still resolves to 30"
    );
    // Direct proof the shift landed: item(1) is 30 (inner idx 4), not OOB/stale.
    assert_eq!(f.item(1), Some(30));
}

// ===========================================================================
// GAP 4 — on_inner_inserted: outer_pos computation (take_while inner_idx<start)
//         at outer_pos > 1, outer_pos == 0, and tail.
// Kills: `< start` -> `<= start` in the outer_pos take_while.
// ===========================================================================

#[test]
fn insert_outer_pos_is_count_of_passers_strictly_before_start() {
    // Inner [6, 7, 8, 9] all pass (kept outer [6,7,8,9]). Insert passer 99 at
    // inner index 2 → outer_pos == 2 (two passers, 6 and 7, strictly before).
    // A `<= start` mutant would count inner_idx 2 (==start, the row that shifts
    // up) as "before" and land the splice at outer_pos 3 → wrong order.
    let inner = EmitList::from(vec![6, 7, 8, 9]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    let (buf, _sub) = capture_emit(&f);
    driver.insert_run(2, &[99]); // backing -> [6, 7, 99, 8, 9]

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 2, len: 1 }],
        "outer_pos == count of passers with inner_idx STRICTLY < start (== 2)"
    );
    assert_eq!(sweep_emit(&f), vec![6, 7, 99, 8, 9]);
}

#[test]
fn insert_at_front_lands_at_outer_pos_zero() {
    // Insert a passer at inner index 0 → no passer precedes it → outer_pos 0.
    let inner = EmitList::from(vec![6, 7, 8]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    let (buf, _sub) = capture_emit(&f);
    driver.insert_run(0, &[99]); // backing -> [99, 6, 7, 8]

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 0, len: 1 }],
        "a front insert lands at outer_pos 0"
    );
    assert_eq!(sweep_emit(&f), vec![99, 6, 7, 8]);
}

#[test]
fn insert_at_tail_lands_at_kept_len() {
    // Insert a passer at the inner tail → outer_pos == kept.len() (append).
    let inner = EmitList::from(vec![6, 7, 8]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    let (buf, _sub) = capture_emit(&f);
    driver.insert_run(3, &[99]); // backing -> [6, 7, 8, 99]

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 3, len: 1 }],
        "a tail insert lands at outer_pos == kept.len() (3)"
    );
    assert_eq!(sweep_emit(&f), vec![6, 7, 8, 99]);
}

// ===========================================================================
// GAP 5 — on_inner_removed: multi-row Removed (len > 1) spanning a MIX of kept
//         and dropped rows, with survivors BOTH below AND above the range.
// Kills: survivor down-shift `-= len` deletion / wrong sign; outer_start /
//        removed_count filter-bound mutations; `>= end` -> `> end`.
// ===========================================================================

#[test]
fn multi_row_remove_partial_overlap_shifts_survivors_above_by_len() {
    // Inner [10, 3, 20, 4, 30, 40] (>5 → kept values [10, 20, 30, 40], inner
    // idx [0, 2, 4, 5]). Remove inner [1, 4) = [3, 20, 4] (len 3). Only 20 was
    // kept → removed_count == 1, outer_start == 1 (10 is below). Survivors 30,40
    // (inner idx 4,5) must shift DOWN by len(3) → inner idx 1,2.
    let inner = EmitList::from(vec![10, 3, 20, 4, 30, 40]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    assert_eq!(sweep_emit(&f), vec![10, 20, 30, 40], "seed kept");

    let (buf, _sub) = capture_emit(&f);
    driver.remove_run(1, 3); // backing -> [10, 30, 40]

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Removed { start: 1, len: 1 }],
        "only 20 vanished: Removed{{start: 1 (outer_start), len: 1 (removed_count)}}"
    );
    let expected = ref_keep(&driver.snapshot(), GT5);
    assert_eq!(expected, vec![10, 30, 40]);
    assert_eq!(
        sweep_emit(&f),
        expected,
        "survivors 30,40 shifted down by len(3); the sweep is the new filtered ground truth"
    );
    // Direct proof of the `-= len` down-shift: item(1)/item(2) resolve (no OOB).
    assert_eq!(f.item(1), Some(30));
    assert_eq!(f.item(2), Some(40));
    assert_eq!(f.item(3), None);
}

#[test]
fn multi_row_remove_of_two_kept_rows_emits_one_contiguous_removed() {
    // Inner [10, 20, 3, 30] (>5 → kept [10,20,30] inner idx [0,1,3]). Remove
    // inner [0, 2) = [10, 20] (both kept, contiguous in outer space) → one
    // Removed{start:0, len:2}; survivor 30 (inner idx 3) shifts to inner idx 1.
    let inner = EmitList::from(vec![10, 20, 3, 30]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    let (buf, _sub) = capture_emit(&f);
    driver.remove_run(0, 2); // backing -> [3, 30]

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Removed { start: 0, len: 2 }],
        "two contiguous kept rows removed → ONE Removed{{start:0, len:2}}"
    );
    let expected = ref_keep(&driver.snapshot(), GT5);
    assert_eq!(expected, vec![30]);
    assert_eq!(sweep_emit(&f), expected);
    assert_eq!(f.item(0), Some(30), "survivor 30 shifted to inner idx 1");
}

// ===========================================================================
// GAP 6 — on_inner_removed: removed_count == 0 early-return when the removed
//         run is all-DROPPED but len > 1 — survivors above STILL shift by len.
// Kills: early-return BEFORE the survivor down-shift; `-= len` -> `-= 1`.
// ===========================================================================

#[test]
fn multi_row_remove_all_dropped_emits_nothing_but_shifts_survivors_by_len() {
    // Inner [10, 3, 4, 20] (>5 → kept [10,20] inner idx [0, 3]). Remove inner
    // [1, 3) = [3, 4] (both dropped, len 2) → removed_count 0, NO emit, but
    // survivor 20 (inner idx 3) must shift DOWN by len(2) → inner idx 1.
    let inner = EmitList::from(vec![10, 3, 4, 20]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    assert_eq!(sweep_emit(&f), vec![10, 20], "seed kept");

    let (buf, _sub) = capture_emit(&f);
    driver.remove_run(1, 2); // backing -> [10, 20]

    assert!(
        buf.borrow().is_empty(),
        "removing a len>1 all-dropped run emits nothing (removed_count == 0)"
    );
    let expected = ref_keep(&driver.snapshot(), GT5);
    assert_eq!(expected, vec![10, 20]);
    assert_eq!(
        sweep_emit(&f),
        expected,
        "the no-emit path still shifted survivor 20 down by len(2); item(1) == 20, not OOB"
    );
    // `-= len`->`-= 1` would leave 20 at inner idx 2 (now OOB after removal) →
    // item(1) would mis-resolve or panic; this pins the multiply-by-len.
    assert_eq!(f.item(1), Some(20));
    assert_eq!(f.item(2), None);
}

// ===========================================================================
// GAP 7 — on_inner_updated: membership-unchanged branch, multi-row Updated
//         (len > 1, outer_len > 1) over a mix of kept + dropped rows.
// Kills: `touched[last] - outer_start + 1` arithmetic mutations; touched[0] vs
//        hardcoded 0; filter-bound `< end` / `>= start` mutations.
// ===========================================================================

#[test]
fn multi_row_update_keeping_membership_emits_updated_over_outer_span() {
    // Inner [10, 3, 20, 30] (>5 → kept [10,20,30] inner idx [0,2,3]). Update
    // inner [0, 3) = [11, 3, 21] (inner0 10->11 stays kept, inner1 3->3 stays
    // dropped, inner2 20->21 stays kept). Membership identical. Touched outer
    // positions: 0 (inner0) and 1 (inner2) → outer span [0, 1], outer_len 2.
    let inner = EmitList::from(vec![10, 3, 20, 30]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    assert_eq!(sweep_emit(&f), vec![10, 20, 30], "seed kept");

    let (buf, _sub) = capture_emit(&f);
    driver.update_run(0, &[11, 3, 21]); // backing -> [11, 3, 21, 30]

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Updated { start: 0, len: 2 }],
        "outer_len = touched[last](1) - touched[0](0) + 1 = 2 over the touched outer span"
    );
    let expected = ref_keep(&driver.snapshot(), GT5);
    assert_eq!(expected, vec![11, 21, 30]);
    assert_eq!(sweep_emit(&f), expected);
}

#[test]
fn multi_row_update_keeping_membership_nonzero_outer_start() {
    // Pin touched[0] != 0: kept rows below the touched span are NOT included.
    // Inner [10, 20, 30, 40] all pass (kept [0,1,2,3]). Update inner [2, 4) =
    // [31, 41] (both stay kept) → touched outer [2, 3], outer_start 2 (NOT 0),
    // outer_len 2. A `touched[0]`->hardcoded-0 mutant emits start:0 → fails.
    let inner = EmitList::from(vec![10, 20, 30, 40]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    let (buf, _sub) = capture_emit(&f);
    driver.update_run(2, &[31, 41]); // backing -> [10, 20, 31, 41]

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Updated { start: 2, len: 2 }],
        "outer_start == touched[0] == 2 (NOT hardcoded 0); outer_len 2"
    );
    assert_eq!(sweep_emit(&f), vec![10, 20, 31, 41]);
}

// ===========================================================================
// GAP 8 — on_inner_updated: touched.is_empty() no-op when an Updated touches
//         only DROPPED rows (dropped -> dropped).
// Kills: deleting `if touched.is_empty() { return }` (index-OOB on empty Vec).
// ===========================================================================

#[test]
fn update_of_only_dropped_rows_emits_nothing() {
    // Inner [10, 3, 20] (>5 → kept [10,20]). Update inner1 3 -> 4 (both fail >5)
    // → membership unchanged AND touched empty → no emit, view unchanged.
    let inner = EmitList::from(vec![10, 3, 20]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    let (buf, _sub) = capture_emit(&f);
    driver.update_run(1, &[4]); // backing -> [10, 4, 20]

    assert!(
        buf.borrow().is_empty(),
        "an Updated touching only dropped rows emits nothing (touched.is_empty no-op)"
    );
    assert_eq!(sweep_emit(&f), vec![10, 20], "the view is unchanged");
}

#[test]
fn multi_row_update_of_only_dropped_rows_emits_nothing() {
    // len>1 dropped->dropped: a deleted `touched.is_empty()` guard would index
    // touched[0] on an empty Vec → panic. Inner [10, 3, 4, 20] (kept [10,20]);
    // update inner [1,3) = [1, 2] (both stay dropped).
    let inner = EmitList::from(vec![10, 3, 4, 20]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    let (buf, _sub) = capture_emit(&f);
    driver.update_run(1, &[1, 2]); // backing -> [10, 1, 2, 20]

    assert!(
        buf.borrow().is_empty(),
        "a multi-row Updated over only-dropped rows emits nothing (no OOB panic on empty touched)"
    );
    assert_eq!(sweep_emit(&f), vec![10, 20]);
}

// ===========================================================================
// GAP 9 — on_inner_updated: `before == after` Vec equality as the membership
//         discriminator — EQUAL-length but DIFFERENT membership must Reset.
// Kills: `before == after` -> `before.len() == after.len()` (optimization
//        mutant) — it would wrongly take the unchanged branch here.
// ===========================================================================

#[test]
fn update_with_equal_length_but_different_membership_emits_reset() {
    // Inner [10, 4, 6, 7] (>5 → kept inner idx [0, 2, 3] == values [10,6,7]).
    // Update inner [1, 3) = [8, 2]: inner1 4->8 (PROMOTES in), inner2 6->2
    // (DEMOTES out). before kept = [0,2,3], after kept = [0,1,3] — SAME length
    // (3), DIFFERENT contents → must emit Reset.
    let inner = EmitList::from(vec![10, 4, 6, 7]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    assert_eq!(sweep_emit(&f), vec![10, 6, 7], "seed kept");

    let (buf, _sub) = capture_emit(&f);
    driver.update_run(1, &[8, 2]); // backing -> [10, 8, 2, 7]

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "equal-length-but-different membership (one in, one out) must emit Reset, \
         NOT take the unchanged Updated branch"
    );
    let expected = ref_keep(&driver.snapshot(), GT5);
    assert_eq!(expected, vec![10, 8, 7]);
    assert_eq!(
        sweep_emit(&f),
        expected,
        "the rebuilt kept map reflects the swapped membership"
    );
}

// ===========================================================================
// GAP 1 & 2 & (handle_inner_change wildcard) — on_inner_reset reached via the
//   listener dispatch by a Moved AND by a genuine Reset.
// Kills: deleting rebuild_kept() in on_inner_reset; notify(Reset)->no-op /
//        other variant; arm-deletion `_ => {}` (Moved/Reset swallowed).
// ===========================================================================

#[test]
fn inner_moved_downgrades_to_exactly_one_reset_via_listener_dispatch() {
    // A real inner Moved (len 1) routed through handle_inner_change's wildcard
    // arm → on_inner_reset → rebuild + ONE Reset. Inner [10, 20, 30] all pass.
    // Move inner row 0 (value 10) to inner index 2 → backing [20, 30, 10].
    let inner = EmitList::from(vec![10, 20, 30]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    assert_eq!(sweep_emit(&f), vec![10, 20, 30], "seed kept");

    let (buf, _sub) = capture_emit(&f);
    driver.move_one(0, 2); // backing -> [20, 30, 10], emits Moved{0,2,1}

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "an inner Moved downgrades to EXACTLY one outer Reset (wildcard arm → on_inner_reset)"
    );
    let expected = ref_keep(&driver.snapshot(), GT5);
    assert_eq!(expected, vec![20, 30, 10]);
    assert_eq!(
        sweep_emit(&f),
        expected,
        "the kept map was rebuilt from the moved inner order (NOT a stale [10,20,30])"
    );
}

#[test]
fn filtered_over_sorted_real_moved_downgrades_to_reset() {
    // The PRODUCTION reachability the gap cites: Filtered-over-Sorted where an
    // inner VecModel::update repositions a kept row, SortedListModel emits a
    // real Moved{from,to,len:1}, which the Filtered proxy receives. No fixture
    // emit seam — a genuine Moved from the Sorted production path.
    //
    // SharedVec over VecModel so the witness can drive the inner update; Sorted
    // ascending; Filtered keeps evens. Inner [2, 4, 6] → sorted [2,4,6] → all
    // even → kept [2,4,6]. Update the inner row holding 6 to 0 → Sorted must
    // REPOSITION it to the front (0 < 2) → emits Moved → Filtered downgrades.
    #[derive(Clone)]
    struct SharedVec(Rc<VecModel<i32>>);
    impl SharedVec {
        fn from(items: Vec<i32>) -> Self {
            SharedVec(Rc::new(VecModel::from(items)))
        }
        fn update(&self, idx: usize, v: i32) {
            self.0.update(idx, v);
        }
    }
    impl ListModel for SharedVec {
        type Item = i32;
        fn len_untracked(&self) -> usize {
            self.0.len_untracked()
        }
        fn item_untracked(&self, i: usize) -> Option<i32> {
            self.0.item_untracked(i)
        }
    }

    impl openapp_model::ModelPublisher for SharedVec {
        type Change = openapp_model::ListChange;

        fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
            self.0.notifier()
        }
    }

    let inner = SharedVec::from(vec![2, 4, 6]);
    let driver = inner.clone();
    let ascending: fn(&i32, &i32) -> Ordering = |a, b| a.cmp(b);
    let sorted = SortedListModel::new(inner, ascending);
    let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
    let f = FilteredListModel::new(sorted, keeps_evens);
    assert_eq!(
        (0..f.len()).map(|o| f.item(o).unwrap()).collect::<Vec<_>>(),
        vec![2, 4, 6],
        "seed sorted-then-filtered view"
    );

    // Capture on the OUTER filtered proxy.
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub: Subscription = f.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });

    // Update inner index 2 (value 6, sorted/filtered outer position 2) to 0.
    // Still even → still kept. Sorted now announces the in-place content change
    // (Updated at the pre-move outer 2, forwarded by Filtered) THEN the reposition
    // (Moved), which Filtered downgrades to one Reset.
    driver.update(2, 0);

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Updated { start: 2, len: 1 }, ListChange::Reset],
        "the sorted content-change Updated forwards through Filtered, then the \
         sorted Moved (kept row repositioned) downgrades to one outer filtered Reset"
    );
    // Post-update sorted-then-filtered ground truth: inner {2,4,0} sorted = [0,2,4],
    // all even → [0, 2, 4].
    let rendered: Vec<i32> = (0..f.len()).map(|o| f.item(o).unwrap()).collect();
    assert_eq!(
        rendered,
        vec![0, 2, 4],
        "the rebuilt kept map reflects the repositioned-then-filtered order"
    );
}

#[test]
fn inner_reset_via_listener_dispatch_rebuilds_against_changed_backing() {
    // A genuine inner Reset routed through handle_inner_change (NOT via
    // flip_predicate). Pre-seed inner [3, 8, 1, 6] (>5 → kept [8, 6]). Change
    // the backing out-of-band to [9, 2, 7] then emit Reset → rebuild against the
    // CHANGED backing → kept [9, 7], one outer Reset.
    let inner = EmitList::from(vec![3, 8, 1, 6]);
    let driver = inner.clone();
    let f = FilteredListModel::new(inner, GT5);
    assert_eq!(sweep_emit(&f), vec![8, 6], "seed kept = [8, 6]");

    let (buf, _sub) = capture_emit(&f);
    driver.reset_to(vec![9, 2, 7]); // backing -> [9, 2, 7], emits Reset

    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "a listener-dispatched inner Reset emits EXACTLY one outer Reset"
    );
    let expected = ref_keep(&driver.snapshot(), GT5);
    assert_eq!(expected, vec![9, 7]);
    assert_eq!(
        sweep_emit(&f),
        expected,
        "the kept map was rebuilt against the CHANGED backing ([9,7], not the stale [8,6])"
    );
}

// NOTE: GAP 10 (flip-to-identical-kept-set still Resets) and GAP 11 (flip
// STORES the new predicate for subsequent incremental changes) are signal-bound
// (`Signal<F>` + `flip_predicate`). The `openapp-signals` runtime is
// thread-affine (debug-mode `assert_main_thread`: the first thread to touch the
// runtime pins it process-wide). libtest runs a binary's `#[test]`s across a
// worker-thread pool, so co-locating signal-touching tests with the 17
// non-signal matrix tests above would race the affinity pin. Those two
// witnesses therefore live in their OWN binary
// (`filtered_flip_predicate_invariants.rs`), merged into a single `#[test]` so
// exactly one thread ever touches signals there — matching the existing
// single-test-per-binary precedent of `filtered_predicate_change_emits_reset`.
