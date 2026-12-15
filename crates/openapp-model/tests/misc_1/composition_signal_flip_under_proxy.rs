//! COMPOSITION GAP WITNESSES — signal-bound `flip_predicate` UNDER / WITHIN a
//! proxy stack (Stage-B, subsystem `composition`).
//!
//! Three production-reachable composition paths that the standalone W-41.1 flip
//! witness (`filtered_flip_predicate_invariants.rs`) does NOT exercise, because
//! they thread the flip's `Reset` through (or beside) ANOTHER proxy:
//!
//!   * GAP A — `flip_predicate` on a signal-bound OUTER Filtered over a plain
//!     Filtered inner: the flip rebuilds the kept map by sweeping the INNER
//!     PROXY's view and emits exactly one outer `Reset`.
//!   * GAP B — `flip_predicate` propagated UP through a `Sorted` layer
//!     (`Sorted<FilteredWithSignal>`): the inner Filtered's flip emits `Reset`
//!     → `Sorted::on_inner_reset` re-sorts the new survivors and emits one outer
//!     `Reset`.
//!   * GAP C — a `Chained<FilteredWithSignal, M2>` whose m1 (the signal Filtered)
//!     is flipped EMPTY: the flip emits a verbatim `Reset` into the chained
//!     view; a SUBSEQUENT m2 push is then offset by the LIVE m1.len() == 0
//!     (verbatim) and `chained.item(0)` routes into m2 — the empty-m1 live-split
//!     boundary.
//!
//! # Why ONE binary, ONE `#[test]`
//!
//! Every prong touches the `openapp-signals` runtime, which is **thread-affine**
//! in debug (the first thread to touch it pins it process-wide,
//! `crates/openapp-signals/src/runtime.rs`). libtest spreads a binary's
//! `#[test]`s across a worker pool, so two signal-touching `#[test]`s in one
//! binary could land on different threads and trip the pin. This file therefore
//! holds all three prongs as a SINGLE `#[test]` (sequential within one body) —
//! exactly the single-test-per-binary precedent of
//! `filtered_flip_predicate_invariants.rs`.
//!
//! Each prong asserts a real captured-change buffer (`== [..]`, element-wise)
//! AND a post-flip `item()` sweep — never a bare bool / return value.

#![allow(clippy::type_complexity)]

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{
    ChainedListModel, FilteredListModel, ListChange, ListModel, SortedListModel, VecModel,
};
use openapp_signals::Signal;

type Pred = fn(&i32) -> bool;

/// Sweep a model's full `item()` view into a `Vec`.
fn sweep<M: ListModel<Item = i32>>(m: &M) -> Vec<i32> {
    (0..m.len()).map(|i| m.item(i).unwrap()).collect()
}

#[test]
fn flip_predicate_composes_through_filtered_sorted_and_chained() {
    // =====================================================================
    // GAP A — flip on a signal-bound OUTER Filtered over a plain Filtered
    //         inner: the rebuild sweeps the INNER PROXY view; exactly one
    //         outer Reset.
    //
    // Inner Filtered keep>0 over [-2, 3, 4, -1, 6] -> inner view [3,4,6].
    // Outer signal-Filtered keep-even over the inner view -> [4,6]. Flip the
    // outer predicate to keep-odd -> rebuild sweeps the inner view [3,4,6],
    // keeps odds -> [3]; emits exactly one Reset.
    //
    // kills_mutant: flip_predicate rebuild_kept not sweeping the inner-PROXY
    // view (would keep a stale set). flip not emitting Reset.
    // =====================================================================
    {
        let src = VecModel::from(vec![-2, 3, 4, -1, 6]);
        let positive: Pred = |x| *x > 0;
        let inner: FilteredListModel<VecModel<i32>, Pred> = FilteredListModel::new(src, positive); // inner view [3,4,6]

        let keep_even: Pred = |x| x % 2 == 0;
        let signal: Signal<Pred> = Signal::new(keep_even);
        let outer: FilteredListModel<FilteredListModel<VecModel<i32>, Pred>, Pred> =
            FilteredListModel::with_signal_predicate(inner, signal.clone());
        assert_eq!(
            sweep(&outer),
            vec![4, 6],
            "even survivors of the inner positive view"
        );

        let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = outer.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });

        let keep_odd: Pred = |x| x % 2 != 0;
        signal.set(keep_odd);
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Reset],
            "GAP A: composed outer flip emits exactly one Reset"
        );
        assert_eq!(
            sweep(&outer),
            vec![3],
            "GAP A: rebuild sweeps the INNER PROXY view [3,4,6] and keeps odds -> [3]"
        );
    }

    // =====================================================================
    // GAP B — flip propagated UP through a Sorted layer
    //         (Sorted<FilteredWithSignal>).
    //
    // Inner signal-Filtered keep>5 over [1..=8] -> [6,7,8]; Sorted asc ->
    // [6,7,8]. Flip the inner Filtered predicate to keep<5 -> Filtered emits
    // Reset -> Sorted::on_inner_reset re-sorts the new survivors [1,2,3,4] ->
    // outer Reset, sorted view [1,2,3,4].
    //
    // kills_mutant: flip_predicate not emitting Reset (Sorted silent, view
    // stale). Sorted on_inner_reset not re-sorting the new survivors.
    // =====================================================================
    {
        let asc: fn(&i32, &i32) -> Ordering = |a, b| a.cmp(b);
        // The signal Filtered must be reachable for `flip_predicate`, so wrap it
        // in an Rc and hand a SHARED handle (`SharedFiltered`) to Sorted.
        let src2 = VecModel::from(vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let keep_gt5: Pred = |x| *x > 5;
        let signal2: Signal<Pred> = Signal::new(keep_gt5);
        let inner_filtered: Rc<FilteredListModel<VecModel<i32>, Pred>> = Rc::new(
            FilteredListModel::with_signal_predicate(src2, signal2.clone()),
        );
        let sorted2: SortedListModel<SharedFiltered> =
            SortedListModel::new(SharedFiltered(Rc::clone(&inner_filtered)), asc);
        assert_eq!(
            sweep(&sorted2),
            vec![6, 7, 8],
            "GAP B: gt5 survivors, sorted"
        );

        let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = sorted2.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });

        let keep_lt5: Pred = |x| *x < 5;
        signal2.set(keep_lt5);
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Reset],
            "GAP B: the inner flip's Reset propagates as exactly one outer Reset"
        );
        assert_eq!(
            sweep(&sorted2),
            vec![1, 2, 3, 4],
            "GAP B: Sorted::on_inner_reset re-sorts the NEW survivors [1,2,3,4]"
        );
    }

    // =====================================================================
    // GAP C — Chained<FilteredWithSignal m1, VecModel m2> flipped EMPTY:
    //         the empty-m1 live-split boundary.
    //
    // m1 = signal-Filtered keep>0 over [3, -1, 5] -> [3,5]. m2 = [100, 200].
    // Chained view [3,5,100,200]. Flip m1 predicate to keep<0 -> m1 becomes
    // [-1] survivors? keep<0 of [3,-1,5] = [-1]. To force EMPTY, flip to a
    // never-true predicate. m1 -> []; the flip's Reset forwards verbatim into
    // the chained view (m1 occupies [0, m1.len())). THEN m2.push(300): offset
    // by LIVE m1.len()==0 -> Inserted{start:2}. chained.item(0) routes into m2.
    //
    // kills_mutant: Chained split from a stale/captured m1.len() (item(0)
    // routes into the empty m1 -> None). offset_change with a frozen non-zero
    // offset.
    // =====================================================================
    {
        let src1 = VecModel::from(vec![3, -1, 5]);
        let keep_pos: Pred = |x| *x > 0;
        let signal3: Signal<Pred> = Signal::new(keep_pos);
        let m1: Rc<FilteredListModel<VecModel<i32>, Pred>> = Rc::new(
            FilteredListModel::with_signal_predicate(src1, signal3.clone()),
        );
        let m2 = Rc::new(VecModel::from(vec![100, 200]));
        let chained: ChainedListModel<FilteredListModel<VecModel<i32>, Pred>, VecModel<i32>> =
            ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
        assert_eq!(
            sweep(&chained),
            vec![3, 5, 100, 200],
            "GAP C: m1 positives ++ m2"
        );

        let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = chained.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });

        // Flip m1 to a never-true predicate -> m1 becomes empty. The flip emits a
        // Reset on m1 which Chained forwards VERBATIM (m1 occupies [0, m1.len())).
        let never: Pred = |_x| false;
        signal3.set(never);
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Reset],
            "GAP C: the m1 flip's Reset forwards verbatim into the chained view"
        );
        assert_eq!(
            sweep(&chained),
            vec![100, 200],
            "GAP C: m1 empty -> chained == m2"
        );
        assert_eq!(m1.len(), 0, "GAP C: m1 is empty after the flip");

        // A subsequent m2 push: offset by the LIVE m1.len() == 0 -> Inserted at
        // chained index 2 (the m2 tail), NOT offset by a frozen old m1.len().
        m2.push(300);
        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Reset, ListChange::Inserted { start: 2, len: 1 },],
            "GAP C: m2 push offset by LIVE m1.len()==0 -> Inserted{{2}}"
        );
        assert_eq!(sweep(&chained), vec![100, 200, 300], "GAP C: m2 tail push");

        // The live-split boundary: with m1 empty (split==0), chained.item(0)
        // routes into m2 and returns m2[0]==100 (NOT None from a stale split).
        assert_eq!(
            chained.item(0),
            Some(100),
            "GAP C: with m1 empty, item(0) routes into m2 via the LIVE split (==0)"
        );
    }
}

// ---------------------------------------------------------------------------
// SharedFiltered — a thin handle that lets the Sorted proxy OWN an inner while a
// driver handle (the `Rc<FilteredListModel>`) still calls `flip_predicate`.
// Cloning shares the same FilteredListModel core + registry.
// ---------------------------------------------------------------------------
#[derive(Clone)]
struct SharedFiltered(Rc<FilteredListModel<VecModel<i32>, Pred>>);

impl ListModel for SharedFiltered {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedFiltered {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}
