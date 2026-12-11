//! CHAINED GAP WITNESSES — the per-variant `offset_change` arms, the
//! `forward_m1` verbatim listener, and the `ListModel` `is_empty` default /
//! empty-half boundaries of `ChainedListModel`.
//!
//! Each test drives a REAL inner mutation through a `ChainedListModel` and
//! asserts the band-aid-immune observable: a captured `ListChange` buffer filled
//! by a downstream `subscribe`d listener (the actual re-emitted `{start, len}` /
//! `{from, to, len}` payload — never a bool / return value), plus the actual
//! stored `item()` value at the boundary. Mutant-kill targets are named per
//! test (see the module-level mapping below).
//!
//! GAP ENTRIES COVERED (Stage-A `chained` `untested[]`):
//!
//!   1. `offset_change` Removed arm (`start + offset`):
//!      `m2_removed_is_offset_by_live_m1_len` (+ live-growth re-drive).
//!   2. `offset_change` Moved arm (`from + offset`, `to + offset`):
//!      `m2_moved_offsets_both_from_and_to` + `m2_moved_swapped_pins_each_addend`.
//!   3. `offset_change` Reset arm (Reset stays Reset, no offset, no swallow):
//!      `m2_reset_stays_reset` + `m1_reset_forwarded_verbatim`.
//!   4. `forward_m1` verbatim listener for Removed/Moved/Reset:
//!      `m1_removed_moved_reset_forwarded_verbatim_un_offset`.
//!   5. `ListModel` `is_empty` default + empty-half boundaries:
//!      `empty_m1_half_offsets_zero`, `empty_m2_half_m1_owns_all`,
//!      `both_empty_len_zero_is_empty_true`.
//!
//! The inner fixture is the same hand-written `TestList` (a `Vec<i32>` backing +
//! the real p5m-01 `ListSubstrate`) that `mapped_chained_translate_changes.rs`
//! uses, EXTENDED with a `reset()` mutator that emits the real
//! `ListChange::Reset` (no production model in-crate emits `Reset` except a
//! fixture emit — exactly the gap the Stage-A audit calls out). Each mutator
//! computes the exact change from live state and `emit`s it through the genuine
//! `Notifier::notify`, so the proxy re-emit fires on the real notify path.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ChainedListModel, ListChange, ListModel, Notifier, Subscription};

/// A minimal hand-written `ListModel`: a `Vec<i32>` backing plus the real p5m-01
/// substrate. Each mutator computes the exact `{start, len}` / `{from, to, len}`
/// from live state and emits it through the genuine `Notifier::notify`. A
/// `reset()` mutator emits the real `ListChange::Reset`.
struct TestList {
    rows: RefCell<Vec<i32>>,
    notifier: Notifier<ListChange>,
}

impl TestList {
    fn from(items: Vec<i32>) -> Self {
        TestList {
            rows: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }
    }

    /// Append one row; emits `Inserted { start: old_len, len: 1 }`.
    fn push(&self, value: i32) {
        let start = self.rows.borrow().len();
        self.rows.borrow_mut().push(value);
        self.notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }

    /// Remove one row at `index`; emits `Removed { start: index, len: 1 }`.
    fn remove(&self, index: usize) {
        self.rows.borrow_mut().remove(index);
        self.notifier.notify(&ListChange::Removed {
            start: index,
            len: 1,
        });
    }

    /// Replace the row at `index`; emits `Updated { start: index, len: 1 }`.
    fn update(&self, index: usize, value: i32) {
        self.rows.borrow_mut()[index] = value;
        self.notifier.notify(&ListChange::Updated {
            start: index,
            len: 1,
        });
    }

    /// Move one row from `from` to `to`; emits `Moved { from, to, len: 1 }`.
    fn mv(&self, from: usize, to: usize) {
        let mut rows = self.rows.borrow_mut();
        let v = rows.remove(from);
        rows.insert(to, v);
        drop(rows);
        self.notifier
            .notify(&ListChange::Moved { from, to, len: 1 });
    }

    /// Replace the WHOLE backing and emit a single `ListChange::Reset`. No
    /// in-crate production model emits `Reset` except a fixture emit (Stage-A
    /// gap); this is the §-specified fixture for the `Reset` arms.
    fn reset(&self, new_rows: Vec<i32>) {
        *self.rows.borrow_mut() = new_rows;
        self.notifier.notify(&ListChange::Reset);
    }
}

impl ListModel for TestList {
    type Item = i32;

    fn len_untracked(&self) -> usize {
        self.rows.borrow().len()
    }

    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.rows.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for TestList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

/// Subscribe a capturing listener onto `chained`, returning the shared buffer
/// and the live `Subscription` (held by the caller so delivery continues).
fn capture(
    chained: &ChainedListModel<TestList, TestList>,
) -> (Rc<RefCell<Vec<ListChange>>>, Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = chained.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

// ===========================================================================
// GAP 1 — `offset_change` Removed arm (`start + offset`).
//
// An m2-side Removed is never driven through Chained elsewhere (inline tests
// only push/update m2; the integration Removed feeds the Mapped proxy). This
// pins the Removed offset = LIVE m1.len().
//
// Kills: replacing `start + offset` with `start` (drop offset) / `start -
// offset` / `start * offset` in the Removed arm, AND match-arm-deletion routing
// Removed to the wildcard verbatim clone (un-offset).
// ===========================================================================

#[test]
fn m2_removed_is_offset_by_live_m1_len() {
    // m1 len 3, m2 len 4. The boundary sits at chained index 3.
    let m1 = Rc::new(TestList::from(vec![0, 1, 2])); // m1.len() == 3
    let m2 = Rc::new(TestList::from(vec![10, 20, 30, 40]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let (buf, _sub) = capture(&chained);

    // Drive an m2-side Removed at inner index 1.
    m2.remove(1); // m2 Removed { start: 1, len: 1 } -> offset by live m1.len()==3

    // The last buffer entry MUST be Removed { start: 1 + 3, len: 1 }.
    //   - drop-offset mutant  -> { start: 1 }  (FAIL: expected 4)
    //   - minus-offset mutant -> usize underflow panic OR a wrong start (FAIL)
    //   - times-offset mutant -> { start: 3 }  (FAIL: expected 4)
    //   - route-to-wildcard   -> verbatim { start: 1 } (FAIL: expected 4)
    let last = buf.borrow().last().cloned().expect("m2 Removed re-emitted");
    assert_eq!(
        last,
        ListChange::Removed { start: 4, len: 1 },
        "an m2 Removed must be re-emitted at `start + live m1.len()` (1 + 3 == 4)"
    );

    // Re-drive after growing m1, to confirm the offset is the LIVE m1.len() — a
    // captured-at-construction offset would still report the old 3.
    m1.push(99); // m1 grows to len 4 (verbatim Inserted, irrelevant to the assert)
    assert_eq!(m1.len(), 4, "m1 grew to 4");
    m2.remove(0); // m2 Removed { start: 0, len: 1 } -> offset by LIVE 4
    let last = buf
        .borrow()
        .last()
        .cloned()
        .expect("second m2 Removed re-emitted");
    assert_eq!(
        last,
        ListChange::Removed { start: 4, len: 1 },
        "after m1 grew to 4, an m2 Removed at inner 0 re-emits at `0 + live 4 == 4` \
         (a frozen offset would report `0 + 3 == 3`)"
    );
}

// ===========================================================================
// GAP 2 — `offset_change` Moved arm (`from + offset`, `to + offset`).
//
// The Moved arm has TWO independent add sites; neither is pinned through
// Chained elsewhere (the `mv` fixture is used only against Mapped, verbatim).
//
// Kills: dropping the offset on `from` only / on `to` only, replacing either
// `+` with `-` or `*`, transposing `from`/`to`, and match-arm-deletion routing
// Moved to the wildcard verbatim clone.
// ===========================================================================

#[test]
fn m2_moved_offsets_both_from_and_to() {
    // m1 len 4, m2 len 3. Distinct expected `from`/`to` pin each addend.
    let m1 = Rc::new(TestList::from(vec![0, 1, 2, 3])); // m1.len() == 4
    let m2 = Rc::new(TestList::from(vec![10, 20, 30]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let (buf, _sub) = capture(&chained);

    // Drive an m2-side Moved from inner 0 to inner 2.
    m2.mv(0, 2); // m2 Moved { from: 0, to: 2, len: 1 } -> both offset by 4

    // Expected: Moved { from: 0 + 4, to: 2 + 4, len: 1 } == { from: 4, to: 6 }.
    //   - drop offset on `from` -> { from: 0, to: 6 }  (FAIL)
    //   - drop offset on `to`   -> { from: 4, to: 2 }  (FAIL)
    //   - transpose from/to     -> { from: 6, to: 4 }  (FAIL)
    //   - route-to-wildcard     -> verbatim { from: 0, to: 2 } (FAIL)
    let last = buf.borrow().last().cloned().expect("m2 Moved re-emitted");
    assert_eq!(
        last,
        ListChange::Moved {
            from: 4,
            to: 6,
            len: 1,
        },
        "an m2 Moved must offset BOTH endpoints by m1.len(): from 0->4, to 2->6 \
         (distinct values pin each addend independently)"
    );
}

#[test]
fn m2_moved_swapped_pins_each_addend() {
    // A from/to-swapped Moved (from > to) so a transposition mutant produces a
    // DIFFERENT, detectable payload than the correct one.
    let m1 = Rc::new(TestList::from(vec![0, 1, 2, 3])); // m1.len() == 4
    let m2 = Rc::new(TestList::from(vec![10, 20, 30]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let (buf, _sub) = capture(&chained);

    m2.mv(2, 0); // m2 Moved { from: 2, to: 0, len: 1 } -> both offset by 4

    // Expected: Moved { from: 6, to: 4 }. A transpose mutant yields { from: 4,
    // to: 6 } (the OTHER test's correct answer), so the two tests together
    // straddle the transposition both ways.
    let last = buf.borrow().last().cloned().expect("m2 Moved re-emitted");
    assert_eq!(
        last,
        ListChange::Moved {
            from: 6,
            to: 4,
            len: 1,
        },
        "the swapped m2 Moved offsets from 2->6 and to 0->4 (a transpose mutant \
         would report from 4, to 6 — caught here)"
    );
}

// ===========================================================================
// GAP 3 — `offset_change` Reset arm (Reset stays Reset, no offset, no swallow).
//
// An m2-side Reset is never driven through Chained; the Reset-needs-no-offset
// behavior is unverified (no in-crate production model emits Reset except a
// fixture emit).
//
// Kills: a mutant swapping the Reset arm body to `Inserted { start: 0, len: 0 }`
// or a clone-with-offset, and any mutant that swallows Reset (no notify) on the
// m2 path.
// ===========================================================================

#[test]
fn m2_reset_stays_reset() {
    let m1 = Rc::new(TestList::from(vec![0, 1])); // m1 len 2
    let m2 = Rc::new(TestList::from(vec![100])); // m2 len 1
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let (buf, _sub) = capture(&chained);

    m2.reset(vec![7, 8, 9]); // m2 emits ListChange::Reset

    // Exactly one entry, and it is Reset (NOT Inserted{0,0}, NOT swallowed).
    //   - swap-to-Inserted{0,0} mutant -> entry is Inserted (FAIL)
    //   - clone-with-offset mutant     -> still Reset (Reset carries no fields;
    //                                     covered, but the swallow + swap mutants
    //                                     are the live ones)
    //   - swallow mutant               -> buffer EMPTY (FAIL on the count below)
    assert_eq!(
        buf.borrow().len(),
        1,
        "an m2 Reset must be re-emitted exactly once (a swallow leaves the buffer empty)"
    );
    assert_eq!(
        buf.borrow()[0],
        ListChange::Reset,
        "an m2 Reset must be forwarded as Reset (NOT Inserted{{0,0}}, NOT offset-mutated)"
    );

    // And the chained view reflects the post-reset m2 contents at the boundary.
    assert_eq!(chained.len(), 2 + 3, "len == m1.len()+m2.len() after reset");
    assert_eq!(
        chained.item(2),
        Some(7),
        "the boundary index (== m1.len()) routes to m2's reset row 0"
    );
}

#[test]
fn m1_reset_forwarded_verbatim() {
    // The m1 verbatim path also forwards Reset unchanged.
    let m1 = Rc::new(TestList::from(vec![0, 1])); // m1 len 2
    let m2 = Rc::new(TestList::from(vec![100])); // m2 len 1
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let (buf, _sub) = capture(&chained);

    m1.reset(vec![5, 6, 7]); // m1 emits ListChange::Reset -> verbatim

    assert_eq!(
        buf.borrow().len(),
        1,
        "an m1 Reset must be re-emitted exactly once (the verbatim path must not swallow it)"
    );
    assert_eq!(
        buf.borrow()[0],
        ListChange::Reset,
        "an m1 Reset must be forwarded as Reset verbatim"
    );
}

// ===========================================================================
// GAP 4 — `forward_m1` verbatim listener for Removed/Moved/Reset.
//
// The m1 closure is a variant-agnostic clone+notify, but only Inserted m1
// changes are driven through Chained elsewhere. No witness proves an m1
// Removed/Moved/Reset reaches downstream VERBATIM and UN-offset.
//
// Kills: a mutant replacing `forward_m1` `change.clone()` with
// `offset_change(change, m1.len())` (offsetting the verbatim half): an m1 Moved
// from 2 to 0 would WRONGLY become from `2+m1.len()` to `0+m1.len()`. Also kills
// dropping notify for some variants.
// ===========================================================================

#[test]
fn m1_removed_moved_reset_forwarded_verbatim_un_offset() {
    // m1.len() is non-zero (4) so a wrongful offset would be VISIBLY different
    // from the verbatim payload. m2 is non-trivial so the chained view is real.
    let m1 = Rc::new(TestList::from(vec![10, 11, 12, 13])); // m1.len() == 4
    let m2 = Rc::new(TestList::from(vec![90, 91]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let (buf, _sub) = capture(&chained);

    // m1 Removed at index 0 -> verbatim Removed { start: 0, len: 1 }.
    m1.remove(0); // backing m1 -> [11,12,13]; len now 3

    // m1 Moved from 2 to 0 -> verbatim Moved { from: 2, to: 0, len: 1 }. An
    // "offset the verbatim half" mutant would emit { from: 2 + 3, to: 0 + 3 } ==
    // { from: 5, to: 3 } — VISIBLY wrong.
    m1.mv(2, 0); // backing m1 -> [13,11,12]

    // m1 Reset -> verbatim Reset.
    m1.reset(vec![1, 2]);

    let got = buf.borrow().clone();
    assert_eq!(
        got,
        vec![
            ListChange::Removed { start: 0, len: 1 },
            ListChange::Moved {
                from: 2,
                to: 0,
                len: 1,
            },
            ListChange::Reset,
        ],
        "every m1 change must forward VERBATIM and UN-offset: an `offset the verbatim half` \
         mutant would turn the Moved {{from:2,to:0}} into {{from:5,to:3}} and shift the Removed; \
         a dropped-notify mutant would shorten this buffer"
    );
}

// ===========================================================================
// GAP 5 — `ListModel` `is_empty` default + empty-half boundaries.
//
// `is_empty()` is never called on a Chained instance, and empty-m1 / empty-m2 /
// both-empty boundaries are untested.
//
// Kills: `len()` mutated to `m1.len() - m2.len()` or to a single operand
// (asymmetric empty-half lengths catch it), `item()` index `< split` mutated to
// `<= split` at split 0, and `is_empty` default replaced by always-true /
// always-false.
// ===========================================================================

#[test]
fn empty_m1_half_offsets_zero() {
    // (A) m1 EMPTY, m2 = [7, 8]. Split is 0: m2 is verbatim at offset 0.
    let m1 = Rc::new(TestList::from(vec![])); // empty
    let m2 = Rc::new(TestList::from(vec![7, 8]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let (buf, _sub) = capture(&chained);

    // len == 0 + 2 == 2. A `m1.len() - m2.len()` mutant -> 0 (underflow panic or
    // 0); a single-operand mutant -> 0 (m1.len()) (FAIL).
    assert_eq!(
        chained.len(),
        2,
        "len of (empty ++ [7,8]) is 2 (a `m1.len()-m2.len()` or single-operand mutant diverges)"
    );
    assert!(
        !chained.is_empty(),
        "a non-empty m2 makes the chain non-empty (an always-true is_empty mutant FAILS)"
    );

    // item(0): with split 0, index 0 is NOT `< 0`, so it routes to m2.item(0).
    // A `< split` -> `<= split` mutant at split 0 would route index 0 to
    // m1.item(0) == None (FAIL: expected Some(7)).
    assert_eq!(
        chained.item(0),
        Some(7),
        "with empty m1 (split 0), item(0) routes to m2's row 0 (a `<= split` mutant routes to \
         empty m1 and returns None)"
    );

    // m2.update(0, 99) -> Updated { start: 0, len: 1 } offset by 0.
    m2.update(0, 99); // m2 Updated { start: 0, len: 1 } -> offset by live m1.len()==0
    let last = buf.borrow().last().cloned().expect("m2 Updated re-emitted");
    assert_eq!(
        last,
        ListChange::Updated { start: 0, len: 1 },
        "with empty m1 the offset is 0 — the m2 Updated re-emits at start 0"
    );
}

#[test]
fn empty_m2_half_m1_owns_all() {
    // (B) m2 EMPTY, m1 = [5, 6]. m1 owns all positions.
    let m1 = Rc::new(TestList::from(vec![5, 6]));
    let m2 = Rc::new(TestList::from(vec![])); // empty
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let (buf, _sub) = capture(&chained);

    // len == 2 + 0 == 2. A single-operand `m2.len()` mutant -> 0 (FAIL).
    assert_eq!(
        chained.len(),
        2,
        "len of ([5,6] ++ empty) is 2 (a `m2.len()` single-operand mutant reports 0)"
    );
    assert!(
        !chained.is_empty(),
        "a non-empty m1 makes the chain non-empty"
    );

    assert_eq!(chained.item(0), Some(5), "item(0) routes to m1's row 0");
    assert_eq!(chained.item(1), Some(6), "item(1) routes to m1's row 1");
    assert_eq!(
        chained.item(2),
        None,
        "item(2) is past the end (m2 is empty) — None, not a panic"
    );

    // m1.update(0, 9) -> verbatim Updated { start: 0, len: 1 }.
    m1.update(0, 9);
    let last = buf.borrow().last().cloned().expect("m1 Updated re-emitted");
    assert_eq!(
        last,
        ListChange::Updated { start: 0, len: 1 },
        "the m1 verbatim path re-emits Updated {{ start: 0, len: 1 }}"
    );
}

#[test]
fn both_empty_len_zero_is_empty_true() {
    // (C) BOTH empty: len 0, is_empty true, item(0) None.
    let m1 = Rc::new(TestList::from(vec![]));
    let m2 = Rc::new(TestList::from(vec![]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));

    assert_eq!(chained.len(), 0, "both halves empty -> len 0");
    assert!(
        chained.is_empty(),
        "both halves empty -> is_empty true (the trait default `len() == 0`); \
         an always-false is_empty mutant FAILS here"
    );
    assert_eq!(
        chained.item(0),
        None,
        "item(0) on an empty chain is None, not a panic"
    );
    assert_eq!(
        chained.item(5),
        None,
        "a far out-of-range index is None too"
    );

    // Grow m1 -> the live len/is_empty must update (proves they re-read live).
    m1.push(42);
    assert_eq!(chained.len(), 1, "after m1.push the live len is 1");
    assert!(!chained.is_empty(), "after the push the chain is non-empty");
    assert_eq!(
        chained.item(0),
        Some(42),
        "item(0) now routes to m1's pushed row"
    );
}
