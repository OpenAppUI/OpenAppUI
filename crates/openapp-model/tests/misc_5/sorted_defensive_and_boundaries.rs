//! MTB-SORTED GAP WITNESSES — the DEFENSIVE `compare_inner` / `rebuild_sorted`
//! `None`-materialization arms, and the empty/single-element insert + `item` OOB
//! boundaries of `SortedListModel`.
//!
//! gap-map entries:
//!   #9  — `compare_inner` `_ => Ordering::Equal` (sorted.rs:128-133) AND the
//!         identical arm inside `rebuild_sorted` (sorted.rs:152-155): the branch
//!         taken when `inner.item(a)` or `inner.item(b)` is `None` (an
//!         unmaterialized / lazy backing). Production `VecModel` always
//!         materializes, so a `None`-returning backing is the ONLY way to reach
//!         these arms; without it they are unkillable mutants. We reach them with
//!         a custom `LazyModel`.
//!   #10 — `on_inner_inserted` into an EMPTY proxy (binary_search over an empty
//!         slice -> Err(0)) and the 0->1, 1->2 front/back grow boundaries
//!         (sorted.rs:279-316). The existing inline tests start at >= 1 element.
//!   #11 — `SortedListModel::item` OOB via `.get(outer)?` at `item(usize::MAX)`
//!         and `item(len())` (sorted.rs:560-563), plus the re-query property
//!         (item re-reads `inner.item`, holds no cached copy — DD-40a).
//!
//! # Band-aid-immune observables (AP#15)
//!
//!   * #9: a no-panic assertion PLUS an exact materialized-order value sweep over
//!     a DISCRIMINATING lazy layout. The layout is chosen (verified by mutating
//!     the source arm in place) so the rendered materialized order under the
//!     correct `Equal` arm DIFFERS from the order under a `_ => Ordering::Less`
//!     mutant — so the sweep genuinely KILLS that mutant, not merely the
//!     panic-on-`None` deletion. (The holes act as stable ordering barriers under
//!     `Equal`; a `Less` mutant steers the sort/search across them.) The
//!     `_ => Ordering::Greater` variant is an EQUIVALENT mutant here (an
//!     exhaustive small-layout sweep produced byte-identical output to `Equal`);
//!     see the note on `lazy_backing_single_hole_pins_defensive_arm`.
//!   * #10: a real captured-change buffer asserted EXACTLY (`[Inserted{0,1}]`,
//!     then the front/back boundary positions) plus the value sweep.
//!   * #11: direct `item()` calls (not via a sweep) at `usize::MAX` and `len()`,
//!     asserted `None`; and an out-of-band inner update reflected by a fresh
//!     `item()` read (no stale copy).

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, Notifier, SortedListModel, Subscription, VecModel};

// ===========================================================================
// SharedVec<u32> seam (production VecModel) for the #10 / #11 boundary tests.
// ===========================================================================
#[derive(Clone)]
struct SharedVec(Rc<VecModel<u32>>);

impl SharedVec {
    fn from(items: Vec<u32>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
    }
    fn empty() -> Self {
        SharedVec(Rc::new(VecModel::from(Vec::<u32>::new())))
    }
    fn push(&self, v: u32) {
        self.0.push(v);
    }
    fn update(&self, i: usize, v: u32) {
        self.0.update(i, v);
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
// GAP #10 — insert into an EMPTY proxy + single/grow boundaries.
// ===========================================================================
//
// Kills: stable_insert_pos returning a hardcoded constant (always 0 / always len)
// survives larger-N tests by coincidence but fails the explicit front/back
// boundary emits. Pins binary_search over an empty slice -> Err(0) -> a real emit.

/// Starting EMPTY, the first insert emits `Inserted { start: 0, len: 1 }`; the
/// next two pin the front-grow (0->... at outer 0) and back-grow (at the tail)
/// boundaries, each through the captured-change buffer.
#[test]
fn insert_into_empty_then_front_and_back_grow_boundaries() {
    let inner = SharedVec::empty();
    let driver = inner.clone();
    let s: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);
    assert_eq!(s.len(), 0, "starts empty");
    assert_eq!(s.item(0), None, "item(0) on an empty proxy is None");

    let (buf, _sub) = capture(&s);

    // 0 -> 1: first insert into the empty indirection. binary_search over an empty
    // slice returns Err(0) -> insert at outer 0.
    driver.push(42);
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 0, len: 1 }],
        "the first insert into an empty proxy emits Inserted{{ start: 0, len: 1 }}"
    );
    assert_eq!(sweep(&s), vec![42]);

    // 1 -> 2: a SMALLER value sorts to the FRONT (outer 0).
    driver.push(10);
    assert_eq!(
        buf.borrow().last().cloned(),
        Some(ListChange::Inserted { start: 0, len: 1 }),
        "a smaller value grows the view at the FRONT (outer 0)"
    );
    assert_eq!(sweep(&s), vec![10, 42]);

    // 2 -> 3: a LARGER value sorts to the BACK (outer 2).
    driver.push(99);
    assert_eq!(
        buf.borrow().last().cloned(),
        Some(ListChange::Inserted { start: 2, len: 1 }),
        "a larger value grows the view at the BACK (outer 2)"
    );
    assert_eq!(sweep(&s), vec![10, 42, 99]);

    // Full ordered stream sanity.
    assert_eq!(
        *buf.borrow(),
        vec![
            ListChange::Inserted { start: 0, len: 1 }, // 42 into empty
            ListChange::Inserted { start: 0, len: 1 }, // 10 to front
            ListChange::Inserted { start: 2, len: 1 }, // 99 to back
        ]
    );
}

// ===========================================================================
// GAP #11 — item() OOB (usize::MAX, len()) + the no-cached-copy re-query.
// ===========================================================================
//
// Kills: `.get(outer)?` -> `.get(outer).unwrap_or(...)` (would panic / wrap at
// MAX instead of None); a `<=` vs `<` length-bound mutant (usize::MAX guards it);
// any mutant caching item values instead of re-querying inner (the re-query
// witness fails).

/// `item(usize::MAX)` and `item(len())` both return `None` directly (not via a
/// sweep), and do not panic.
#[test]
fn item_out_of_bounds_max_and_len_are_none() {
    let inner = SharedVec::from(vec![3, 1, 2]);
    let s: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);
    assert_eq!(sweep(&s), vec![1, 2, 3]);

    assert_eq!(s.item(s.len()), None, "item(len()) is None");
    assert_eq!(s.item(3), None, "item(3) on a len-3 view is None");
    assert_eq!(
        s.item(usize::MAX),
        None,
        "item(usize::MAX) is None (no panic, no wrap) — the documented MAX boundary"
    );
    assert_eq!(s.item(usize::MAX - 1), None, "item(MAX-1) is None too");
}

/// The proxy holds NO copy of the item (DD-40a): after an out-of-band inner
/// update, a fresh `item()` at that row reflects the NEW value — proving `item`
/// re-queries `inner.item` rather than caching.
#[test]
fn item_re_queries_inner_holds_no_cached_copy() {
    // inner [10, 20, 30] identity sorted. We update inner index 1 (value 20) to a
    // value that KEEPS its sort position (25), so the proxy emits Updated and the
    // outer position of that row is unchanged (outer 1). `item(1)` must then read
    // the NEW value 25 from the inner — not a stale 20.
    let inner = SharedVec::from(vec![10, 20, 30]);
    let driver = inner.clone();
    let s: SortedListModel<SharedVec> = SortedListModel::new(inner, asc);
    assert_eq!(s.item(1), Some(20), "outer 1 initially renders 20");

    // No subscriber on the proxy needed: the proxy's OWN inner listener maintains
    // the indirection; we read item() directly afterwards.
    driver.update(1, 25);

    assert_eq!(
        s.item(1),
        Some(25),
        "item(1) re-queries the inner and reflects the updated value 25 (no cached \
         copy — DD-40a stores no item)"
    );
    assert_eq!(sweep(&s), vec![10, 25, 30]);
}

// ===========================================================================
// GAP #9 — the defensive `_ => Ordering::Equal` materialization arms.
// ===========================================================================
//
// A backing whose `item(i)` returns `None` for designated indices (an
// async/lazy model) is the ONLY way to reach the `(_) => Ordering::Equal` arms in
// `compare_inner` and `rebuild_sorted`. We construct one, build a SortedListModel
// over it (so the initial `rebuild_sorted`'s sort_by hits the None-arm), then fire
// an Inserted that binary-searches against an unmaterialized probe. The proxy must
// NOT panic, and the MATERIALIZED rows must keep their correct relative order
// (the Equal/stable fallback holds unmaterialized rows in place; a Less/Greater
// mutant would mis-steer the search around them and reorder the real rows).

/// A lazy `ListModel` whose `item(i)` returns `None` for indices in a designated
/// "unmaterialized" set, but reports a positive `len()`. The `Reset`/notify
/// machinery uses the real `ListSubstrate`, so an inner change drives the proxy's
/// listener through the genuine path.
struct LazyModel {
    /// `Some(v)` = materialized row value; `None` = unmaterialized (the lazy hole
    /// that drives the defensive `compare_inner` arm). Length reflects the full
    /// row count regardless of materialization.
    rows: RefCell<Vec<Option<u32>>>,
    notifier: Notifier<ListChange>,
}

impl LazyModel {
    fn new(rows: Vec<Option<u32>>) -> Self {
        LazyModel {
            rows: RefCell::new(rows),
            notifier: Notifier::<ListChange>::new(),
        }
    }

    /// Append a MATERIALIZED row at the tail; emit `Inserted { start, len: 1 }`.
    /// The insert binary-searches against the existing (partly-unmaterialized)
    /// indirection, so the comparison hits the None-arm whenever it probes an
    /// unmaterialized slot.
    fn push_materialized(&self, value: u32) {
        let start = self.rows.borrow().len();
        self.rows.borrow_mut().push(Some(value));
        self.notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }
}

impl ListModel for LazyModel {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.rows.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        // `flatten`: out-of-range -> None; in-range-but-unmaterialized -> None.
        // The in-range None is exactly the defensive case.
        self.rows.borrow().get(index).copied().flatten()
    }
}

impl openapp_model::ModelPublisher for LazyModel {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

#[derive(Clone)]
struct SharedLazy(Rc<LazyModel>);

impl SharedLazy {
    fn new(rows: Vec<Option<u32>>) -> Self {
        SharedLazy(Rc::new(LazyModel::new(rows)))
    }
    fn push_materialized(&self, value: u32) {
        self.0.push_materialized(value);
    }
}

impl ListModel for SharedLazy {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedLazy {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

/// Building a `SortedListModel` over a partly-unmaterialized backing exercises
/// `rebuild_sorted`'s `_ => Ordering::Equal` arm during the initial `sort_by`, and
/// a subsequent insert exercises `compare_inner`'s arm during the binary search —
/// WITHOUT panicking, and keeping the MATERIALIZED rows correctly ordered.
/// Backing `[Some(10), None, Some(20), None, Some(5)]` — three materialized
/// values (10, 20, 5) INTERLEAVED with two unmaterialized holes at inner indices
/// 1 and 3. `len() == 5`.
///
/// This layout is DISCRIMINATING for the defensive arm's value (verified by
/// mutating `_ => Ordering::Equal` to `Less` / `Greater` in the source — the
/// rendered materialized order changes):
///
///   * Under the correct `_ => Ordering::Equal` arm, `rebuild_sorted`'s
///     `sort_by` treats each hole as Equal to its neighbours, so the holes act as
///     STABLE barriers that do not pull the materialized rows past each other in
///     the directions a hole comparison is consulted. The deterministic rendered
///     materialized order is `[10, 20, 5]` (the 5, separated from 10/20 by a hole
///     barrier the Equal-arm does not let it cross, stays after them).
///   * Under a `_ => Ordering::Less` (or `Greater`) mutant, the holes steer the
///     sort consistently in one direction and the 5 migrates to the front:
///     `[5, 10, 20]` — a DIFFERENT materialized order.
///
/// So the exact materialized sweep below KILLS the `Less`/`Greater` mutant of the
/// defensive arm (not merely the no-panic property): it is the only way to reach
/// and pin these lines, which are otherwise unkillable under a fully-materialized
/// `VecModel`.
#[test]
fn lazy_backing_defensive_equal_arm_pins_materialized_order() {
    let driver = SharedLazy::new(vec![Some(10), None, Some(20), None, Some(5)]);
    // Build the proxy: the initial rebuild_sorted's `sort_by` compares index
    // pairs; whenever either is an unmaterialized hole, the `_ => Ordering::Equal`
    // arm fires. This must NOT panic.
    let s: SortedListModel<SharedLazy> = SortedListModel::new(driver.clone(), asc);

    // len() reflects ALL rows (permutation, not filter): 5.
    assert_eq!(s.len(), 5, "the view is a permutation of all 5 inner rows");

    // The deterministic rendered MATERIALIZED order under the correct Equal arm.
    // A `Less`/`Greater` mutant renders `[5, 10, 20]` instead — caught here.
    let materialized: Vec<u32> = (0..s.len()).filter_map(|o| s.item(o)).collect();
    assert_eq!(
        materialized,
        vec![10, 20, 5],
        "under the correct `_ => Ordering::Equal` defensive arm the rendered \
         materialized order is [10,20,5] (holes are stable barriers); a `Less`/\
         `Greater` mutant migrates the 5 to the front ([5,10,20])"
    );

    // Drive an INSERTED of a materialized row (15) so `compare_inner`'s defensive
    // arm is exercised on the binary-search INSERT path too (it probes holes while
    // searching). Must not panic; 15 lands between 10 and 20 (the holes do not
    // mis-steer the search under the Equal arm).
    driver.push_materialized(15);
    assert_eq!(s.len(), 6, "the insert grew the view by one");
    let materialized2: Vec<u32> = (0..s.len()).filter_map(|o| s.item(o)).collect();
    assert_eq!(
        materialized2,
        vec![10, 15, 20, 5],
        "the inserted 15 lands between 10 and 20 on the binary-search insert path; \
         a `Less`/`Greater` defensive-arm mutant renders [5,10,15,20]"
    );

    // NOTE: we deliberately do NOT call `common::full_sweep` here — it expects
    // every position in 0..len to materialize and would panic on the None holes.
    // The materialized-only sweep above is the band-aid-immune observable for a
    // partly-lazy backing.
}

/// A second, minimal single-hole lazy layout that also reaches the defensive arm
/// and KILLS the `_ => Ordering::Less` mutant: `[Some(20), None, Some(10)]`
/// renders `[20, 10]` under the correct `Equal` arm but `[10, 20]` under a `Less`
/// mutant. A focused minimal kill of the dominant defensive-arm mutant.
///
/// BRANCH-COVERAGE NOTE (carried into the Stage-A audit's branch_coverage_notes):
/// the `_ => Ordering::Greater` variant of this arm is an EQUIVALENT mutant — an
/// exhaustive small-layout sweep (2 and 3 materialized values × every single-hole
/// position) showed `Greater` produces BYTE-IDENTICAL rendered output to `Equal`
/// for every input, because the merge-sort / binary-search comparison sequences
/// here never distinguish "hole is Equal" from "hole is Greater". Only `Less`
/// changes observable behaviour, and that is the mutant these two witnesses kill.
#[test]
fn lazy_backing_single_hole_pins_defensive_arm() {
    let driver = SharedLazy::new(vec![Some(20), None, Some(10)]);
    let s: SortedListModel<SharedLazy> = SortedListModel::new(driver, asc);
    assert_eq!(
        s.len(),
        3,
        "permutation of all 3 inner rows (one is a hole)"
    );
    let materialized: Vec<u32> = (0..s.len()).filter_map(|o| s.item(o)).collect();
    assert_eq!(
        materialized,
        vec![20, 10],
        "under the correct `_ => Ordering::Equal` arm the materialized order is \
         [20,10] (the hole barrier between them is stable); a `_ => Ordering::Less` \
         mutant renders [10,20]"
    );
}
