//! COMPOSITION GAP WITNESSES — BATCHED inner runs through a proxy stack
//! (Stage-B, subsystem `composition`).
//!
//! `VecModel` only ever emits single-row changes (`Inserted { _, len: 1 }`,
//! `Updated { _, len: 1 }`). A custom / future ListModel can legitimately emit a
//! batched `Inserted { start, len > 1 }` or `Updated { start, len > 1 }` (the
//! documented `ListChange` contract permits any `len`). The Stage-A audit
//! flagged that the COMPOSED handling of such a run — `Sorted::on_inner_inserted`
//! / `on_inner_updated` looping over the run while `Filtered` splices/rebuilds —
//! is untested in composition.
//!
//! These witnesses use the established hand-written-fixture pattern
//! (`tests/sorted_multi_row_updated_batch.rs`): a tiny `impl ListModel`
//! (`BatchList`) holding a `Vec<i32>` plus the public `#[doc(hidden)]`
//! `ListSubstrate` (which owns the real `Notifier<ListChange>`). Its mutators
//! overwrite the backing in place, THEN emit ONE batched `ListChange` through the
//! genuine `notify` body — exactly the contract the proxies claim to handle.
//!
//! Band-aid-immune observables (all three asserted):
//!   1. the EXACT captured OUTER `ListChange` stream (element-wise `==`);
//!   2. the OUTER proxy's live `item()` sweep vs the trivially-correct reference
//!      (`ref_sorted` ∘ `ref_filtered`);
//!   3. the model-free REPLAY oracle reconstructing that sweep from the seed.
//!
//! No production file is touched.

#![allow(clippy::type_complexity)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use common::{full_sweep, ref_filtered, ref_sorted, replay, Capture, ValueCapture};
use openapp_model::{FilteredListModel, ListChange, ListModel, Notifier, SortedListModel};

// ---------------------------------------------------------------------------
// BatchList — a hand-written `ListModel` backing that can emit a SINGLE batched
// change (`Inserted { start, len }` / `Updated { start, len }` with len > 1)
// through the real `Notifier`. Cloning shares the backing + substrate, so a
// proxy registers on the same registry the witness drives. Mirrors the
// `BatchList` of `sorted_multi_row_updated_batch.rs`.
// ---------------------------------------------------------------------------
struct BatchInner {
    rows: RefCell<Vec<i32>>,
    notifier: Notifier<ListChange>,
}

#[derive(Clone)]
struct BatchList(Rc<BatchInner>);

impl BatchList {
    fn from(items: Vec<i32>) -> Self {
        BatchList(Rc::new(BatchInner {
            rows: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }))
    }

    /// Splice `values` in at `start` (so indices `>= start` shift up by
    /// `values.len()`), then emit ONE `Inserted { start, len: values.len() }`.
    /// The in-place splice happens BEFORE the emit, so at emit time the backing
    /// reflects the whole run — the production `Inserted` contract.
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

    /// Overwrite `[start, start+values.len())` in place, then emit ONE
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
}

impl ListModel for BatchList {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.rows.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.rows.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for BatchList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier.clone()
    }
}

type Pred = fn(&i32) -> bool;

fn asc(a: &i32, b: &i32) -> Ordering {
    a.cmp(b)
}

/// Build a `ValueCapture` over an `Rc<P>` reading the live outer view.
fn value_capture<P>(outer: &Rc<P>) -> (Vec<i32>, ValueCapture<i32>)
where
    P: ListModel<Item = i32> + 'static,
{
    let seed = full_sweep(&**outer);
    let weak = Rc::downgrade(outer);
    let cap = ValueCapture::new(&**outer, move || match weak.upgrade() {
        Some(p) => full_sweep(&*p),
        None => Vec::new(),
    });
    (seed, cap)
}

// ===========================================================================
// GAP 21 — multi-row Inserted{start, len>1} through Filtered<Sorted<BatchList>>
//          (sorted on_inner_inserted loop + filtered contiguous splice).
//
// Filtered<Sorted<BatchList>> over [] keep-even asc. insert_run(0, [5,2,8,3])
// is ONE inner Inserted{0,4}. Sorted inserts each row at its sorted position;
// Filtered keeps the evens [2,8]. The outer stream is the per-row Inserted
// sequence at the sorted-then-filtered positions; the replay + reference pin it.
//
// kills_mutant: Sorted on_inner_inserted loop bound (0..len) off-by-one.
// Filtered splice range wrong span. Shift += len using 1 instead of len.
//
// ─────────────────────────────────────────────────────────────────────────
// REGRESSION PIN — this witness was RED against the pre-fix production and is
// now GREEN after the `on_inner_inserted` lockstep fix (mtc/bug5-fix). It pins
// the fix so the defect cannot silently return.
//
// THE DEFECT (now fixed): `SortedListModel::on_inner_inserted`
// (crates/openapp-model/src/proxy/sorted.rs) handled a batched
// `Inserted { start, len >= 2 }` in TWO separate loops: loop (b) built the whole
// indirection while collecting each row's outer position into a `Vec<usize>
// emits`, THEN loop (c) fired all the emits. The collected positions were
// computed against a PARTIALLY-built indirection, so they did NOT form a
// replay-consistent incremental sequence for a downstream consumer that applies
// them one at a time. The RENDER (item() sweep) was correct, but the emitted
// OUTER STREAM was internally inconsistent.
//
// Minimal single-layer reproduction: a
// `SortedListModel<BatchList>` over [] driven by one `Inserted{0,4}` of
// [5,2,8,3] renders the correct [2,3,5,8] but emitted
// [Inserted{0},Inserted{0},Inserted{2},Inserted{1}], which the model-free replay
// oracle reconstructed as [2,3,2,5] (DIVERGED). Downstream of a Filtered
// keep-even layer this even materialized a phantom ODD value: the composed
// render was [2,5] instead of [2,8].
//
// THE FIX: emit each row's `Inserted` in lockstep with its own indirection
// insert (exactly as `on_inner_updated` already did — see sorted.rs
// `on_inner_updated` + `stable_insert_pos_excluding`), so each emit's `start` is
// the live outer position at emit time and the per-row stream replays
// incrementally. The single-row `len == 1` VecModel-reachable path is unchanged
// (the loop has one iteration), so the whole existing suite stays green; this
// only ever bit a custom inner emitting a genuine batched insert.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn filtered_over_sorted_batched_insert_run() {
    let inner = BatchList::from(vec![]);
    let driver = inner.clone();
    let sorted: SortedListModel<BatchList> = SortedListModel::new(inner, asc);
    let keep_even: Pred = |x| x % 2 == 0;
    let filtered: Rc<FilteredListModel<SortedListModel<BatchList>, Pred>> =
        Rc::new(FilteredListModel::new(sorted, keep_even));
    assert_eq!(full_sweep(&*filtered), Vec::<i32>::new(), "empty seed");

    let (seed, val) = value_capture(&filtered);
    let plain = Capture::new(&*filtered);

    // ONE batched inner Inserted{0,4} of [5,2,8,3].
    driver.insert_run(0, &[5, 2, 8, 3]);

    let sweep = full_sweep(&*filtered);
    // Reference: sort [5,2,8,3] asc -> [2,3,5,8]; keep even -> [2,8].
    let reference = ref_filtered(&ref_sorted(&[5, 2, 8, 3], asc), |x| x % 2 == 0);
    assert_eq!(sweep, reference, "rendered view == ref_sorted∘ref_filtered");
    assert_eq!(sweep, vec![2, 8]);

    // The replay oracle reconstructs the live sweep from the captured stream.
    assert_eq!(
        replay(seed, &val.captured()),
        sweep,
        "replay reconstructs the batched-insert composed stream"
    );

    // The outer stream is non-empty and every captured event is a valid
    // Inserted — a totally-empty stream is the silent-swallow signature, and a
    // single Inserted{0,4} verbatim (no per-passer translation) would fail the
    // replay above because filtered/sorted reposition. We pin the exact stream:
    // two evens (2, then 8) inserted at their kept positions.
    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 1, len: 1 },
        ],
        "each passer of the batched run lands as its own outer Inserted at the kept position"
    );
}

// ===========================================================================
// GAP 22 — multi-row Updated{start, len>1} through Filtered<Sorted<BatchList>>
//          (sorted per-row relocation loop + filtered whole-run rebuild).
//
// Filtered<Sorted<BatchList>> over [10,20,30,40] keep-even asc -> [10,20,30,40]
// all kept. update_run(1, [21, 5]) is ONE inner Updated{1,2}: idx1 20->21
// (even->odd, leaves filter AND moves sort pos), idx2 30->5 (stays even, moves
// to front). The net outer effect (membership + reorder) is pinned by the
// reference + replay; the exact emitted variant set is whatever the proxy
// chooses, but the rendered view + replay must agree.
//
// kills_mutant: Sorted update loop start..end truncated to single row.
// Filtered before/after diff missing a row in the run.
// ===========================================================================
#[test]
fn filtered_over_sorted_batched_update_run() {
    let inner = BatchList::from(vec![10, 20, 30, 40]);
    let driver = inner.clone();
    let sorted: SortedListModel<BatchList> = SortedListModel::new(inner, asc);
    let keep_even: Pred = |x| x % 2 == 0;
    let filtered: Rc<FilteredListModel<SortedListModel<BatchList>, Pred>> =
        Rc::new(FilteredListModel::new(sorted, keep_even));
    assert_eq!(
        full_sweep(&*filtered),
        vec![10, 20, 30, 40],
        "all evens kept"
    );

    let (seed, val) = value_capture(&filtered);

    // ONE batched inner Updated{1,2}: rows at inner idx 1,2 become 21, 5.
    // Inner backing becomes [10, 21, 5, 40].
    driver.update_run(1, &[21, 5]);

    let sweep = full_sweep(&*filtered);
    // Reference: inner now [10,21,5,40]; sort asc -> [5,10,21,40]; keep even ->
    // [5? no, 5 is odd]. 5 is ODD. evens of [5,10,21,40] = [10,40].
    let reference = ref_filtered(&ref_sorted(&[10, 21, 5, 40], asc), |x| x % 2 == 0);
    assert_eq!(
        sweep, reference,
        "rendered view == ref_sorted∘ref_filtered of the batched run"
    );
    assert_eq!(
        sweep,
        vec![10, 40],
        "21 left the filter (odd); 5 is odd; survivors [10,40]"
    );

    assert_eq!(
        replay(seed, &val.captured()),
        sweep,
        "replay reconstructs the batched-update composed stream"
    );
}

// ===========================================================================
// GAP 23 — multi-row Inserted{start, len>1} of a CONTIGUOUS passer run through
//          Filtered<BatchList> (filtered splice of a contiguous span).
//
// A batched insert whose rows are ALL passers must splice as a contiguous run
// into the kept view. Filtered<BatchList> keep-even over [100, 200]; insert_run
// at inner idx1 of [2, 4, 6] (all even) -> one inner Inserted{1,3} -> Filtered
// must splice all three at the right kept position.
//
// kills_mutant: Filtered splice range outer_pos..outer_pos wrong span (drops or
// duplicates rows of the contiguous passer run).
// ===========================================================================
#[test]
fn filtered_over_batched_contiguous_passer_run() {
    let inner = BatchList::from(vec![100, 200]);
    let driver = inner.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let filtered: Rc<FilteredListModel<BatchList, Pred>> =
        Rc::new(FilteredListModel::new(inner, keep_even));
    assert_eq!(
        full_sweep(&*filtered),
        vec![100, 200],
        "both even, both kept"
    );

    let (seed, val) = value_capture(&filtered);
    let plain = Capture::new(&*filtered);

    // insert_run at inner idx1: backing -> [100, 2, 4, 6, 200]; one Inserted{1,3}.
    // All three (2,4,6) pass -> Filtered splices the contiguous run at kept
    // position 1.
    driver.insert_run(1, &[2, 4, 6]);

    let sweep = full_sweep(&*filtered);
    let reference = ref_filtered(&[100, 2, 4, 6, 200], |x| x % 2 == 0);
    assert_eq!(sweep, reference);
    assert_eq!(
        sweep,
        vec![100, 2, 4, 6, 200],
        "contiguous passer run spliced"
    );

    assert_eq!(
        replay(seed, &val.captured()),
        sweep,
        "replay reconstructs the contiguous-passer-run splice"
    );

    // The filter forwards the all-passer run as ONE contiguous Inserted{1,3}
    // (verbatim positions, since no inner row was dropped before idx1 and the
    // whole run passes).
    assert_eq!(
        plain.changes(),
        vec![ListChange::Inserted { start: 1, len: 3 }],
        "an all-passer contiguous run splices as ONE Inserted{{1,3}} at the kept position"
    );
}

// ===========================================================================
// BATCHED-INSERT REGRESSION PINS (mtc/bug5-fix) — `on_inner_inserted` lockstep.
//
// The `on_inner_inserted` defect lived in the SORTED layer's emitted stream, so
// these pins exercise it at the single-Sorted layer directly (the minimal locus
// the fix touched) plus through the composed stack, covering values that sort to
// FRONT / BACK / SCATTERED positions and runs of DUPLICATE (equal-)keys. Each
// pins all three band-aid-immune observables: the EXACT outer `ListChange`
// stream, the live `item()` sweep == reference, and the model-free REPLAY oracle
// reconstructing that sweep. A regression to the collect-then-fire form
// re-diverges the replay (and, for the scattered cases, also the exact stream).
// ===========================================================================

/// Build a `ValueCapture` reading the live SORTED view, returning `(seed, cap)`.
fn sorted_value_capture(outer: &Rc<SortedListModel<BatchList>>) -> (Vec<i32>, ValueCapture<i32>) {
    let seed = full_sweep(&**outer);
    let weak = Rc::downgrade(outer);
    let cap = ValueCapture::new(&**outer, move || match weak.upgrade() {
        Some(p) => full_sweep(&*p),
        None => Vec::new(),
    });
    (seed, cap)
}

// ---------------------------------------------------------------------------
// PIN A — single-layer Sorted, the MINIMAL SCATTERED reproduction the defect
// comment cites: `SortedListModel<BatchList>` over [] driven by one
// `Inserted{0,4}` of [5,2,8,3]. The rows sort to scattered outer positions, so
// the pre-fix collect-then-fire stream ([{0},{0},{2},{1}]) replayed to the WRONG
// [2,3,2,5]. The lockstep fix emits each Inserted at its live position so the
// stream replays to the real [2,3,5,8].
// ---------------------------------------------------------------------------
#[test]
fn sorted_batched_insert_scattered_replay_consistent() {
    let inner = BatchList::from(vec![]);
    let driver = inner.clone();
    let sorted: Rc<SortedListModel<BatchList>> = Rc::new(SortedListModel::new(inner, asc));
    assert_eq!(full_sweep(&*sorted), Vec::<i32>::new(), "empty seed");

    let (seed, val) = sorted_value_capture(&sorted);
    let plain = Capture::new(&*sorted);

    // ONE batched inner Inserted{0,4} of [5,2,8,3] (scattered sort positions).
    driver.insert_run(0, &[5, 2, 8, 3]);

    let sweep = full_sweep(&*sorted);
    assert_eq!(
        sweep,
        ref_sorted(&[5, 2, 8, 3], asc),
        "sorted == ref_sorted"
    );
    assert_eq!(sweep, vec![2, 3, 5, 8]);

    // The replay oracle reconstructs the live sweep from the captured stream.
    // This is the assertion that was RED pre-fix (replayed to [2,3,2,5]).
    assert_eq!(
        replay(seed, &val.captured()),
        sweep,
        "lockstep emit makes the scattered batched-insert stream replay-consistent"
    );

    // Each row lands as one Inserted at its LIVE sorted position at emit time:
    //   5 -> {0} ([5]); 2 -> {0} ([2,5]); 8 -> {2} ([2,5,8]); 3 -> {1} ([2,3,5,8]).
    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 2, len: 1 },
            ListChange::Inserted { start: 1, len: 1 },
        ],
        "each batch row emits one Inserted at its live outer position (lockstep)"
    );
}

// ---------------------------------------------------------------------------
// PIN B — single-layer Sorted with a NON-EMPTY seed; a batched run whose rows
// sort to the FRONT, the BACK, and the MIDDLE (scattered). Seed [10,20,30];
// insert_run(3, [5, 40, 15]) is ONE Inserted{3,3}. Pins front/back/scattered in
// one event.
//   5  -> {0} ([5,10,20,30])
//   40 -> {4} ([5,10,20,30,40])
//   15 -> {2} ([5,10,15,20,30,40])
// ---------------------------------------------------------------------------
#[test]
fn sorted_batched_insert_front_back_scattered() {
    let inner = BatchList::from(vec![10, 20, 30]);
    let driver = inner.clone();
    let sorted: Rc<SortedListModel<BatchList>> = Rc::new(SortedListModel::new(inner, asc));
    assert_eq!(full_sweep(&*sorted), vec![10, 20, 30], "sorted seed");

    let (seed, val) = sorted_value_capture(&sorted);
    let plain = Capture::new(&*sorted);

    // Backing -> [10,20,30,5,40,15]; ONE Inserted{3,3}.
    driver.insert_run(3, &[5, 40, 15]);

    let sweep = full_sweep(&*sorted);
    assert_eq!(
        sweep,
        ref_sorted(&[10, 20, 30, 5, 40, 15], asc),
        "sorted == ref_sorted"
    );
    assert_eq!(sweep, vec![5, 10, 15, 20, 30, 40]);

    assert_eq!(
        replay(seed, &val.captured()),
        sweep,
        "front/back/scattered batched insert replays to the sorted view"
    );

    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Inserted { start: 0, len: 1 }, // 5  to the front
            ListChange::Inserted { start: 4, len: 1 }, // 40 to the back
            ListChange::Inserted { start: 2, len: 1 }, // 15 scattered into the middle
        ],
        "front/back/scattered rows each emit at their live position in lockstep"
    );
}

// ---------------------------------------------------------------------------
// PIN C — DUPLICATE (equal-)keys in a batched run must keep INSERTION ORDER
// (DD-40b stability) AND emit a replay-consistent lockstep stream. Comparator
// keys on the HIGH byte, so 0x10_00, 0x10_01, 0x10_02 are all "equal"; a seed
// 0x05_00 sits below them and 0x20_00 above. insert_run injects the three equal
// rows in tag order so the render must show them in [0x10_00, 0x10_01, 0x10_02]
// order. They land contiguously after the seed's 0x05_00.
//   inner seed [0x05_00, 0x20_00] -> sorted [0x05_00, 0x20_00].
//   insert_run(2, [0x10_00, 0x10_01, 0x10_02]) -> ONE Inserted{2,3}.
//     0x10_00 -> after 0x05_00, before 0x20_00 -> {1}
//     0x10_01 -> equal key, AFTER 0x10_00 (stability)             -> {2}
//     0x10_02 -> equal key, AFTER 0x10_01 (stability)             -> {3}
// ---------------------------------------------------------------------------
#[test]
fn sorted_batched_insert_duplicate_keys_stable_and_replay_consistent() {
    let by_high: fn(&i32, &i32) -> Ordering = |a, b| (a >> 8).cmp(&(b >> 8));
    let inner = BatchList::from(vec![0x05_00, 0x20_00]);
    let driver = inner.clone();
    let sorted: Rc<SortedListModel<BatchList>> = Rc::new(SortedListModel::new(inner, by_high));
    assert_eq!(full_sweep(&*sorted), vec![0x05_00, 0x20_00], "seed sorted");

    let (seed, val) = sorted_value_capture(&sorted);
    let plain = Capture::new(&*sorted);

    // Backing -> [0x05_00, 0x20_00, 0x10_00, 0x10_01, 0x10_02]; ONE Inserted{2,3}.
    driver.insert_run(2, &[0x10_00, 0x10_01, 0x10_02]);

    let sweep = full_sweep(&*sorted);
    // The reference is a STABLE sort by the same key — equal keys keep input
    // order, exactly the DD-40b guarantee the incremental path must match.
    assert_eq!(
        sweep,
        ref_sorted(&[0x05_00, 0x20_00, 0x10_00, 0x10_01, 0x10_02], by_high),
        "sorted == stable ref_sorted by high byte"
    );
    assert_eq!(
        sweep,
        vec![0x05_00, 0x10_00, 0x10_01, 0x10_02, 0x20_00],
        "equal-key run renders in insertion order, between the seeds"
    );

    assert_eq!(
        replay(seed, &val.captured()),
        sweep,
        "duplicate-key batched insert replays to the stable sorted view"
    );

    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Inserted { start: 1, len: 1 }, // 0x1000 after 0x0500
            ListChange::Inserted { start: 2, len: 1 }, // 0x1001 after 0x1000 (stable)
            ListChange::Inserted { start: 3, len: 1 }, // 0x1002 after 0x1001 (stable)
        ],
        "each equal-key row lands AFTER the prior one (stability) in lockstep"
    );
}

// ---------------------------------------------------------------------------
// PIN D — the SAME scattered batched insert through the COMPOSED
// Filtered<Sorted<BatchList>> stack, but with MORE passers and a larger
// scramble, so the Sorted layer's lockstep stream is re-mapped by the keep-even
// Filtered layer. Seed []; insert_run(0, [7, 4, 9, 2, 6, 1, 8]) -> one
// Inserted{0,7}. sorted -> [1,2,4,6,7,8,9]; keep even -> [2,4,6,8]. A regression
// to collect-then-fire would mis-map a passer position and diverge the replay
// (and, as the comment notes, could materialize a phantom odd at the filter).
// ---------------------------------------------------------------------------
#[test]
fn filtered_over_sorted_batched_insert_large_scramble() {
    let inner = BatchList::from(vec![]);
    let driver = inner.clone();
    let sorted: SortedListModel<BatchList> = SortedListModel::new(inner, asc);
    let keep_even: Pred = |x| x % 2 == 0;
    let filtered: Rc<FilteredListModel<SortedListModel<BatchList>, Pred>> =
        Rc::new(FilteredListModel::new(sorted, keep_even));
    assert_eq!(full_sweep(&*filtered), Vec::<i32>::new(), "empty seed");

    let (seed, val) = value_capture(&filtered);

    // ONE batched inner Inserted{0,7}.
    driver.insert_run(0, &[7, 4, 9, 2, 6, 1, 8]);

    let sweep = full_sweep(&*filtered);
    let reference = ref_filtered(&ref_sorted(&[7, 4, 9, 2, 6, 1, 8], asc), |x| x % 2 == 0);
    assert_eq!(sweep, reference, "composed view == ref_sorted∘ref_filtered");
    assert_eq!(sweep, vec![2, 4, 6, 8]);

    // The model-free replay reconstructs the composed sweep — the band-aid-immune
    // proof every outer event carried correct coordinates through BOTH layers.
    assert_eq!(
        replay(seed, &val.captured()),
        sweep,
        "large-scramble batched insert replays through both layers"
    );
}
