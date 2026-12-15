//! COMPOSITION GAP WITNESSES — the proxy-stack CHANGE matrix (Stage-B,
//! subsystem `composition`).
//!
//! The Stage-A audit flagged a family of PRODUCTION-REACHABLE composed-change
//! paths that the existing `substrate_proxy_stack_matrix.rs` (which drives a
//! fixed five-op sequence per pair and only asserts the replay oracle) does NOT
//! pin precisely: it never asserts the EXACT outer `ListChange` stream a
//! *specific* composed mutation produces, so a mutant that swaps a translated
//! variant (Moved→Updated, membership-Reset→Updated, a swallow→phantom) can
//! survive while the per-step replay still happens to reconstruct the sweep.
//!
//! Each witness here drives ONE carefully-chosen inner mutation against a
//! specific 2-deep (or 3-deep) proxy nesting and asserts THREE band-aid-immune
//! observables simultaneously:
//!
//!   1. the EXACT captured OUTER `ListChange` stream (`Capture` — element-wise
//!      `==`), so a wrong/dropped/phantom variant is RED;
//!   2. the OUTER proxy's live `item()` sweep (`full_sweep`), so a render-desync
//!      is RED;
//!   3. the model-free REPLAY oracle (`replay(seed, captured) == full_sweep`),
//!      so a coordinate/value error in the stream is RED independently of (2).
//!
//! No production file is touched. The witnesses compose the p5m-40/41/42/43
//! proxies exactly as a host would. The exact mutant each kills is named in the
//! block comment above each test (from the Stage-A `kills_mutant` field).
//!
//! Signal-bound flips, batched (`len>1`) inner runs, and the DD5 notify-guard
//! independence invariant live in sibling files
//! (`composition_signal_flip_under_proxy.rs`,
//! `composition_batched_inner_runs.rs`,
//! `composition_notify_guard_independence.rs`) — kept separate because they need
//! the signal runtime / a custom batching substrate / a panicking listener.

// The nested proxy types are spelled out deliberately so each nesting is pinned
// at the type level — the whole point of a composition matrix.
#![allow(clippy::type_complexity)]

#[allow(unused_imports)]
use crate::common;

use std::cmp::Ordering;
use std::rc::Rc;

use common::{full_sweep, replay, Capture, CapturedChange, ValueCapture};
use openapp_model::{
    ChainedListModel, FilteredListModel, ListChange, ListModel, MappedListModel, SortedListModel,
    VecModel,
};

// ---------------------------------------------------------------------------
// Shared source: an `Rc<VecModel<i32>>` behind a thin delegating handle.
// Cloning yields another handle to the SAME `VecModel` (same data + registry),
// so a proxy subscribes into the registry the witness drives — the documented
// `model.clone()` shared-handle backing (MODEL_VIEW.md:303). Identical to the
// helper in `substrate_proxy_stack_matrix.rs`.
// ---------------------------------------------------------------------------
#[derive(Clone)]
struct SharedVec(Rc<VecModel<i32>>);

impl SharedVec {
    fn from(items: Vec<i32>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
    }
    fn push(&self, v: i32) {
        self.0.push(v);
    }
    fn update(&self, i: usize, v: i32) {
        self.0.update(i, v);
    }
    fn clear(&self) {
        self.0.clear();
    }
}

impl ListModel for SharedVec {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedVec {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

// Type aliases for the proxies (closure types pinned via fn-ptrs so the nesting
// is monomorphic and spelled out).
type Asc = SortedListModel<SharedVec>;
type Pred = fn(&i32) -> bool;

fn asc(a: &i32, b: &i32) -> Ordering {
    a.cmp(b)
}
fn desc(a: &i32, b: &i32) -> Ordering {
    b.cmp(a)
}

/// Build a `ValueCapture` over an `Rc<P>` whose snapshot reads the live outer
/// view (so the replay seed/stream are coherent), returning the pre-window seed
/// and the live capture.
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

/// Assert the full band-aid-immune triple for `outer`: the exact captured outer
/// `ListChange` stream equals `expected`, the live sweep equals `rendered`, and
/// the value-replay oracle reconstructs that sweep from `seed`.
fn assert_triple<P>(
    label: &str,
    plain: &Capture,
    expected: &[ListChange],
    outer: &P,
    rendered: &[i32],
    seed: &[i32],
    val: &ValueCapture<i32>,
) where
    P: ListModel<Item = i32>,
{
    assert_eq!(
        plain.changes(),
        expected,
        "[{label}] exact outer change stream"
    );
    let sweep = full_sweep(outer);
    assert_eq!(
        sweep, rendered,
        "[{label}] live item() sweep after mutation"
    );
    let stream: Vec<CapturedChange<i32>> = val.captured();
    let replayed = replay(seed.to_vec(), &stream);
    assert_eq!(
        replayed, sweep,
        "[{label}] replay(seed, captured) reconstructs the live sweep\n  seed={seed:?}\n  \
         replayed={replayed:?}\n  sweep={sweep:?}"
    );
}

// ===========================================================================
// GAP 1 — Filtered<Sorted> Updated→Moved routed through Filtered's
//         on_inner_reset wildcard arm (filtered.rs:117-128).
//
// All-even [10,20,30] keep-even -> sorted [10,20,30] -> kept all. Inner
// Updated idx0 (10->100): still even, now largest; Sorted relocates -> Moved.
// Filtered routes Moved through its on_inner_reset wildcard, rebuilds kept,
// emits ONE Reset.
//
// kills_mutant: Filtered wildcard arm (Moved) -> no-op (empty stream + render
// desync). Sorted Updated->Moved forced to Updated.
// ===========================================================================
#[test]
fn filtered_over_sorted_updated_moved_routes_through_wildcard_reset() {
    let src = SharedVec::from(vec![10, 20, 30]);
    let driver = src.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let sorted: Asc = SortedListModel::new(src, asc);
    let filtered: Rc<FilteredListModel<Asc, Pred>> =
        Rc::new(FilteredListModel::new(sorted, keep_even));
    assert_eq!(
        full_sweep(&*filtered),
        vec![10, 20, 30],
        "initial kept view"
    );

    let (seed, val) = value_capture(&filtered);
    let plain = Capture::new(&*filtered);

    driver.update(0, 100); // 10 -> 100: still even, Sorted -> Moved{0,2}

    assert_triple(
        "Filtered<Sorted> Updated->Moved->wildcard Reset",
        &plain,
        // Sorted now announces the content change (Updated at the pre-move
        // position, forwarded by Filtered since membership is unchanged) BEFORE
        // the reposition Moved, which Filtered routes through its wildcard Reset.
        &[ListChange::Updated { start: 0, len: 1 }, ListChange::Reset],
        &*filtered,
        &[20, 30, 100],
        &seed,
        &val,
    );
}

// ===========================================================================
// GAP 2 — Filtered<Sorted> membership-CHANGED Reset via a Sorted Updated
//         (NOT Moved) (filtered.rs:230-259).
//
// [10,20,30] keep-even. Inner Updated idx1 (20->21): odd (leaves filter) and
// still sorts at pos1 so Sorted emits Updated{1,1} (NOT Moved). Filtered's
// before!=after -> Reset.
//
// kills_mutant: Filtered before==after comparison inverted (would emit Updated
// leaving 21 visible). Sorted from==to forced always-Moved.
// ===========================================================================
#[test]
fn filtered_over_sorted_membership_changed_via_sorted_updated_emits_reset() {
    let src = SharedVec::from(vec![10, 20, 30]);
    let driver = src.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let sorted: Asc = SortedListModel::new(src, asc);
    let filtered: Rc<FilteredListModel<Asc, Pred>> =
        Rc::new(FilteredListModel::new(sorted, keep_even));
    assert_eq!(full_sweep(&*filtered), vec![10, 20, 30]);

    let (seed, val) = value_capture(&filtered);
    let plain = Capture::new(&*filtered);

    driver.update(1, 21); // 20 -> 21: odd (leaves filter), same sort pos => Sorted Updated{1,1}

    assert_triple(
        "Filtered<Sorted> membership-changed -> Reset",
        &plain,
        &[ListChange::Reset],
        &*filtered,
        &[10, 30],
        &seed,
        &val,
    );
}

// ===========================================================================
// GAP 3 — Filtered<Sorted> membership-UNCHANGED Updated via a Sorted Updated
//         (filtered.rs:230-254). The ONLY composed path producing an outer
//         Updated.
//
// [10,20,30] keep-even. Inner Updated idx1 (20->22): still even (membership
// unchanged), same sort pos -> Sorted Updated{1,1} -> Filtered before==after
// -> Updated{start:outer,len:1}.
//
// kills_mutant: Filtered outer_start/outer_len arithmetic off-by-one. Sorted
// Updated-same-pos emitting Moved.
// ===========================================================================
#[test]
fn filtered_over_sorted_membership_unchanged_emits_updated() {
    let src = SharedVec::from(vec![10, 20, 30]);
    let driver = src.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let sorted: Asc = SortedListModel::new(src, asc);
    let filtered: Rc<FilteredListModel<Asc, Pred>> =
        Rc::new(FilteredListModel::new(sorted, keep_even));
    assert_eq!(full_sweep(&*filtered), vec![10, 20, 30]);

    let (seed, val) = value_capture(&filtered);
    let plain = Capture::new(&*filtered);

    driver.update(1, 22); // 20 -> 22: still even, same sort pos => Sorted Updated{1,1}

    assert_triple(
        "Filtered<Sorted> membership-unchanged -> Updated",
        &plain,
        &[ListChange::Updated { start: 1, len: 1 }],
        &*filtered,
        &[10, 22, 30],
        &seed,
        &val,
    );
}

// ===========================================================================
// GAP 4 — Filtered<Sorted> multi-event: a VecModel::clear emits Removed{0,4};
//         Sorted publishes the committed view ONCE — the vanished outer
//         positions 0..4 are contiguous, so one Removed{0,4} (a scattered set
//         would be a Reset) — which reaches Filtered::on_inner_removed.
//
// [3,2,1,4] keep-even -> sorted [1,2,3,4] kept outer [1,3] -> [2,4]. clear()
// -> Sorted Removed{0,4} -> Filtered drops both kept rows as one contiguous
// outer run -> outer [Removed{0,2}], render [].
//
//
// kills_mutant: Sorted on_inner_removed >= end survivor-shift mutant (survives
// single-layer; killed by two-layer replay). Filtered removed_count==0
// early-return inverted.
// ===========================================================================
#[test]
fn filtered_over_sorted_clear_forwards_one_contiguous_removed() {
    let src = SharedVec::from(vec![3, 2, 1, 4]);
    let driver = src.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let sorted: Asc = SortedListModel::new(src, asc);
    let filtered: Rc<FilteredListModel<Asc, Pred>> =
        Rc::new(FilteredListModel::new(sorted, keep_even));
    assert_eq!(
        full_sweep(&*filtered),
        vec![2, 4],
        "sorted-then-filtered evens"
    );

    let (seed, val) = value_capture(&filtered);
    let plain = Capture::new(&*filtered);

    driver.clear();

    assert_triple(
        "Filtered<Sorted> clear -> one contiguous Removed",
        &plain,
        &[ListChange::Removed { start: 0, len: 2 }],
        &*filtered,
        &[],
        &seed,
        &val,
    );
}

// ===========================================================================
// GAP 5 — Sorted<Filtered> on_inner_inserted: a passer insert threads through
//         Filtered (Inserted verbatim) then Sorted binary-search-relocates;
//         a non-passer is swallowed by Filtered so Sorted stays silent
//         (filtered.rs:134-178 as inner of a re-emitting Sorted).
//
// Sorted<Filtered>([30,10,20] keep-even) -> filtered [30,10,20] -> sorted
// [10,20,30]. push(7): odd, Filtered swallows -> Sorted silent (NO outer).
// push(40): even, Filtered Inserted{3} -> Sorted Inserted{3} (40 sorts last).
//
// kills_mutant: Filtered passers.is_empty early-return removed (phantom into
// Sorted). Sorted stable_insert_pos Equal->Less flip.
// ===========================================================================
#[test]
fn sorted_over_filtered_passer_inserts_nonpasser_swallowed() {
    let src = SharedVec::from(vec![30, 10, 20]);
    let driver = src.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let filtered: FilteredListModel<SharedVec, Pred> = FilteredListModel::new(src, keep_even);
    let sorted: Rc<SortedListModel<FilteredListModel<SharedVec, Pred>>> =
        Rc::new(SortedListModel::new(filtered, asc));
    assert_eq!(full_sweep(&*sorted), vec![10, 20, 30]);

    // --- push(7): odd -> Filtered swallow -> Sorted silent. NO outer event.
    {
        let (seed, val) = value_capture(&sorted);
        let plain = Capture::new(&*sorted);
        driver.push(7);
        assert!(
            plain.changes().is_empty(),
            "non-passer (odd 7) swallowed by Filtered -> Sorted silent; got {:?}",
            plain.changes()
        );
        assert_eq!(full_sweep(&*sorted), vec![10, 20, 30], "view unchanged");
        // replay over an empty stream is the seed itself, which equals the sweep.
        assert_eq!(replay(seed, &val.captured()), full_sweep(&*sorted));
    }

    // --- push(40): even -> Filtered Inserted -> Sorted relocate to last.
    {
        let (seed, val) = value_capture(&sorted);
        let plain = Capture::new(&*sorted);
        driver.push(40);
        assert_triple(
            "Sorted<Filtered> passer push(40)",
            &plain,
            &[ListChange::Inserted { start: 3, len: 1 }],
            &*sorted,
            &[10, 20, 30, 40],
            &seed,
            &val,
        );
    }
}

// ===========================================================================
// GAP 6 — Sorted::on_inner_reset reached via an upstream Filtered Reset in
//         Sorted<Filtered> (sorted.rs:357-360).
//
// Sorted<Filtered>([30,10,20] keep-even) -> filtered [30,10,20] -> sorted
// [10,20,30]. Inner Updated idx1 (10->11): crosses filter (even->odd) ->
// Filtered emits Reset -> Sorted wildcard -> on_inner_reset re-sorts -> outer
// Reset. render [20,30].
//
// kills_mutant: Sorted wildcard (Reset routing) -> no-op (keeps stale 10).
// Sorted rebuild_sorted clear-then-extend mutant.
// ===========================================================================
#[test]
fn sorted_over_filtered_inner_reset_resorts_and_emits_reset() {
    let src = SharedVec::from(vec![30, 10, 20]);
    let driver = src.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let filtered: FilteredListModel<SharedVec, Pred> = FilteredListModel::new(src, keep_even);
    let sorted: Rc<SortedListModel<FilteredListModel<SharedVec, Pred>>> =
        Rc::new(SortedListModel::new(filtered, asc));
    assert_eq!(full_sweep(&*sorted), vec![10, 20, 30]);

    let (seed, val) = value_capture(&sorted);
    let plain = Capture::new(&*sorted);

    driver.update(1, 11); // inner idx1 value 10 -> 11: even->odd, Filtered Reset

    assert_triple(
        "Sorted<Filtered> upstream Reset -> Sorted::on_inner_reset",
        &plain,
        &[ListChange::Reset],
        &*sorted,
        &[20, 30],
        &seed,
        &val,
    );
}

// ===========================================================================
// GAP 7 — Mapped<Sorted> forwards a real Sorted Moved verbatim
//         (mapped.rs:108-142 downstream of sorted.rs:212-245).
//
// Mapped<Sorted>([10,20,30] asc, project i32->String). Inner Updated idx0
// (10->99) => Sorted Moved{0,2} forwarded verbatim by Mapped => outer
// [Moved{0,2,1}], mapped sweep ["20","30","99"].
//
// kills_mutant: Mapped forward closure dropping/translating Moved
// (mapped.rs:120-132). Sorted Moved from/to swap.
// ===========================================================================
#[test]
fn mapped_over_sorted_forwards_moved_verbatim() {
    let src = SharedVec::from(vec![10, 20, 30]);
    let driver = src.clone();
    let sorted: Asc = SortedListModel::new(src, asc);
    let to_string: fn(&i32) -> String = |x| x.to_string();
    let mapped: Rc<MappedListModel<Asc, String, fn(&i32) -> String>> =
        Rc::new(MappedListModel::new(sorted, to_string));
    assert_eq!(
        full_sweep(&*mapped),
        vec!["10".to_string(), "20".into(), "30".into()]
    );

    // Exact outer-stream capture (String-typed view) + sweep. The replay oracle
    // is exercised on the i32 inner-sorted layer in GAP-shared tests; here the
    // load-bearing proof is the exact Moved variant forwarded + the String sweep.
    let plain = Capture::new(&*mapped);

    driver.update(0, 99); // Sorted Moved{from:0,to:2,len:1}

    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Updated { start: 0, len: 1 },
            ListChange::Moved {
                from: 0,
                to: 2,
                len: 1
            }
        ],
        "Mapped forwards the Sorted content-change Updated then the Moved VERBATIM \
         (same from/to/len)"
    );
    assert_eq!(
        full_sweep(&*mapped),
        vec!["20".to_string(), "30".into(), "99".into()],
        "projected sweep after the move"
    );
}

// ===========================================================================
// GAP 8 — Mapped<Filtered> forwards a Filtered membership-Reset verbatim
//         (mapped.rs:108-142).
//
// Mapped<Filtered>([10,20,30] keep-even, project i32->String). Inner Updated
// idx1 (20->21): crosses filter -> Filtered Reset -> Mapped forwards Reset
// verbatim. mapped render projected[10,30].
//
// kills_mutant: Mapped Reset-forward dropped. Filtered membership-Reset
// suppressed.
// ===========================================================================
#[test]
fn mapped_over_filtered_forwards_membership_reset() {
    let src = SharedVec::from(vec![10, 20, 30]);
    let driver = src.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let filtered: FilteredListModel<SharedVec, Pred> = FilteredListModel::new(src, keep_even);
    let to_string: fn(&i32) -> String = |x| x.to_string();
    let mapped: Rc<
        MappedListModel<FilteredListModel<SharedVec, Pred>, String, fn(&i32) -> String>,
    > = Rc::new(MappedListModel::new(filtered, to_string));
    assert_eq!(
        full_sweep(&*mapped),
        vec!["10".to_string(), "20".into(), "30".into()]
    );

    let plain = Capture::new(&*mapped);

    driver.update(1, 21); // 20 -> 21: even->odd, Filtered Reset

    assert_eq!(
        plain.changes(),
        vec![ListChange::Reset],
        "Mapped forwards the Filtered membership-Reset verbatim"
    );
    assert_eq!(
        full_sweep(&*mapped),
        vec!["10".to_string(), "30".into()],
        "projected survivors after the membership-Reset"
    );
}

// ===========================================================================
// GAP 9 — Filtered<Mapped>: the filter operates on PROJECTED values
//         (filtered.rs:134-178 as outer of Mapped).
//
// Filtered<Mapped>([1,2,3], map x*10, keep>15) -> projected [10,20,30] keep>15
// -> [20,30]. push(1): ->10, fails -> NO outer. push(5): ->50, passes ->
// Mapped Inserted{4} verbatim -> Filtered Inserted{2}. render [20,30,50].
//
// kills_mutant: Mapped projection not applied before filter (filter sees raw 5
// not 50). Filtered take_while off-by-one.
// ===========================================================================
#[test]
fn filtered_over_mapped_filter_sees_projected_values() {
    let src = SharedVec::from(vec![1, 2, 3]);
    let driver = src.clone();
    let times10: fn(&i32) -> i32 = |x| x * 10;
    let mapped: MappedListModel<SharedVec, i32, fn(&i32) -> i32> =
        MappedListModel::new(src, times10);
    let keep_gt15: Pred = |x| *x > 15;
    let filtered: Rc<FilteredListModel<MappedListModel<SharedVec, i32, fn(&i32) -> i32>, Pred>> =
        Rc::new(FilteredListModel::new(mapped, keep_gt15));
    assert_eq!(full_sweep(&*filtered), vec![20, 30], "projected, kept >15");

    // --- push(1) -> projects to 10, fails >15 -> NO outer.
    {
        let plain = Capture::new(&*filtered);
        driver.push(1);
        assert!(
            plain.changes().is_empty(),
            "raw 1 -> projected 10 fails >15 -> swallowed; got {:?}",
            plain.changes()
        );
        assert_eq!(full_sweep(&*filtered), vec![20, 30], "view unchanged");
    }

    // --- push(5) -> projects to 50, passes >15 -> Filtered Inserted at end.
    {
        let (seed, val) = value_capture(&filtered);
        let plain = Capture::new(&*filtered);
        driver.push(5);
        assert_triple(
            "Filtered<Mapped> projected passer push(5->50)",
            &plain,
            &[ListChange::Inserted { start: 2, len: 1 }],
            &*filtered,
            &[20, 30, 50],
            &seed,
            &val,
        );
    }
}

// ===========================================================================
// GAP 10 — Chained<Sorted, VecModel> offset Moved: m1(Sorted) emits Moved
//          forwarded verbatim; a later m2 push offsets by LIVE m1.len()
//          (chained.rs:111-149 + 162-195).
//
// m1=Sorted([10,20,30] asc), m2=VecModel([100,200]). Update m1 inner idx0
// (10->99) => Sorted Moved{0,2} forwarded verbatim into the chained view.
// Then m2.push(300) => offset by LIVE m1.len()==3 => Inserted{start:5,len:1}.
// render [20,30,99,100,200,300].
//
// kills_mutant: Chained m1-forward translating instead of verbatim.
// offset_change Moved arm dropping offset. Frozen-at-construction m1.len().
// ===========================================================================
#[test]
fn chained_sorted_m1_moved_verbatim_then_m2_offset_by_live_len() {
    let src1 = SharedVec::from(vec![10, 20, 30]);
    let driver1 = src1.clone();
    let sorted_m1: Rc<Asc> = Rc::new(SortedListModel::new(src1, asc));
    let m2 = Rc::new(VecModel::from(vec![100, 200]));
    let chained: Rc<ChainedListModel<Asc, VecModel<i32>>> =
        Rc::new(ChainedListModel::new(Rc::clone(&sorted_m1), Rc::clone(&m2)));
    assert_eq!(full_sweep(&*chained), vec![10, 20, 30, 100, 200]);

    let (seed, val) = value_capture(&chained);
    let plain = Capture::new(&*chained);

    // m1 update -> Sorted [Updated{0}, Moved{0,2}] forwarded verbatim into chained
    // coords (m1 occupies [0,3), so no offset).
    driver1.update(0, 99);
    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Updated { start: 0, len: 1 },
            ListChange::Moved {
                from: 0,
                to: 2,
                len: 1
            }
        ],
        "m1(Sorted) content-change Updated then Moved forwarded VERBATIM at the \
         same offset (m1 occupies [0,3))"
    );
    assert_eq!(full_sweep(&*chained), vec![20, 30, 99, 100, 200]);

    // m2 push -> offset by LIVE m1.len()==3 => Inserted at outer index 5.
    m2.push(300);
    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Updated { start: 0, len: 1 },
            ListChange::Moved {
                from: 0,
                to: 2,
                len: 1
            },
            ListChange::Inserted { start: 5, len: 1 },
        ],
        "m2 push offset by LIVE m1.len()==3 => Inserted{{5}}"
    );
    assert_eq!(full_sweep(&*chained), vec![20, 30, 99, 100, 200, 300]);
    assert_eq!(
        replay(seed, &val.captured()),
        full_sweep(&*chained),
        "replay reconstructs the composed Moved+offset-Inserted stream"
    );
}

// ===========================================================================
// GAP 11 — Chained<Filtered, Sorted> heterogeneous halves, offset Updated
//          (chained.rs:162-195).
//
// m1=Filtered(even)[2,4], m2=Sorted(asc)[10,20,30]. render [2,4,10,20,30].
// d1.push(6) => Filtered Inserted{2} verbatim. d2.update(0,99) (30->99, keeps
// last sorted pos) => Sorted Updated{2} offset by LIVE m1.len()==3 =>
// Updated{5}. render [2,4,6,10,20,99].
//
// kills_mutant: offset_change Updated arm not offsetting. Filtered Inserted not
// verbatim as m1. m1.len() read from m2.
// ===========================================================================
#[test]
fn chained_filtered_and_sorted_halves_offset_updated() {
    let src1 = SharedVec::from(vec![2, 4]);
    let driver1 = src1.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let m1_filtered: Rc<FilteredListModel<SharedVec, Pred>> =
        Rc::new(FilteredListModel::new(src1, keep_even));

    let src2 = SharedVec::from(vec![10, 20, 30]);
    let driver2 = src2.clone();
    let m2_sorted: Rc<Asc> = Rc::new(SortedListModel::new(src2, asc));

    let chained: Rc<ChainedListModel<FilteredListModel<SharedVec, Pred>, Asc>> = Rc::new(
        ChainedListModel::new(Rc::clone(&m1_filtered), Rc::clone(&m2_sorted)),
    );
    assert_eq!(full_sweep(&*chained), vec![2, 4, 10, 20, 30]);

    let (seed, val) = value_capture(&chained);
    let plain = Capture::new(&*chained);

    // m1 (Filtered) passer push -> Inserted{2} verbatim (m1 occupies [0,2)).
    driver1.push(6);
    assert_eq!(
        plain.changes(),
        vec![ListChange::Inserted { start: 2, len: 1 }],
        "m1(Filtered) passer Inserted forwarded verbatim at the m1 tail (outer 2)"
    );
    assert_eq!(full_sweep(&*chained), vec![2, 4, 6, 10, 20, 30]);

    // m2 (Sorted) update keeping last sorted pos -> Updated{2} offset by LIVE
    // m1.len()==3 -> Updated{5}. src2=[10,20,30]; inner idx2 holds 30; update it
    // to 99 (still the LARGEST, so it stays at sorted pos 2 => Sorted Updated,
    // NOT Moved).
    driver2.update(2, 99);
    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Inserted { start: 2, len: 1 },
            ListChange::Updated { start: 5, len: 1 },
        ],
        "m2(Sorted) Updated offset by LIVE m1.len()==3 -> Updated{{5}}"
    );
    assert_eq!(full_sweep(&*chained), vec![2, 4, 6, 10, 20, 99]);
    assert_eq!(
        replay(seed, &val.captured()),
        full_sweep(&*chained),
        "replay reconstructs the heterogeneous-halves composed stream"
    );
}

// ===========================================================================
// GAP 12 — Mapped<Chained> forwards an offset m2 change verbatim
//          (mapped.rs:108-142 as outer of Chained).
//
// Mapped<Chained>(m1=[1,2], m2=[3,4,5], map x*100). render
// [100,200,300,400,500]. m2.update(0,9) => Chained Updated{2} (offset by
// m1.len()==2) => Mapped forwards Updated{2} verbatim. render
// [100,200,900,400,500].
//
// kills_mutant: Chained m2 offset zeroed under Mapped (Updated{0} corrupts m1).
// Mapped not projecting at offset boundary.
// ===========================================================================
#[test]
fn mapped_over_chained_forwards_offset_m2_update_verbatim() {
    let m1 = Rc::new(VecModel::from(vec![1, 2]));
    let m2 = Rc::new(VecModel::from(vec![3, 4, 5]));
    let chained: ChainedListModel<VecModel<i32>, VecModel<i32>> =
        ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let times100: fn(&i32) -> i32 = |x| x * 100;
    let mapped: Rc<
        MappedListModel<ChainedListModel<VecModel<i32>, VecModel<i32>>, i32, fn(&i32) -> i32>,
    > = Rc::new(MappedListModel::new(chained, times100));
    assert_eq!(full_sweep(&*mapped), vec![100, 200, 300, 400, 500]);

    let (seed, val) = value_capture(&mapped);
    let plain = Capture::new(&*mapped);

    m2.update(0, 9); // m2 idx0 -> Chained offset by m1.len()==2 -> Updated{2}

    assert_triple(
        "Mapped<Chained> offset m2 update verbatim",
        &plain,
        &[ListChange::Updated { start: 2, len: 1 }],
        &*mapped,
        &[100, 200, 900, 400, 500],
        &seed,
        &val,
    );
}

// ===========================================================================
// GAP 13 — 3-DEEP Filtered<Sorted<Mapped>> Reset propagation
//          (mapped/sorted/filtered).
//
// Filtered<Sorted<Mapped>>([1,2,3], map x*10, asc, keep (x/10)%2==0):
// projected [10,20,30] sorted [10,20,30] keep tens-even -> [20]. Inner Updated
// idx0 (1->4): mapped 10->40, Sorted relocates to end, Filter now keeps 40 ->
// outer Reset. render [20,40].
//
// kills_mutant: ANY of Mapped Moved-drop / Sorted relocate-skip / Filtered
// Moved->Reset arm removal — each survives the current suite, killed by
// render-desync.
// ===========================================================================
#[test]
fn three_deep_filtered_sorted_mapped_reset_propagation() {
    let src = SharedVec::from(vec![1, 2, 3]);
    let driver = src.clone();
    let times10: fn(&i32) -> i32 = |x| x * 10;
    let mapped: MappedListModel<SharedVec, i32, fn(&i32) -> i32> =
        MappedListModel::new(src, times10);
    let sorted: SortedListModel<MappedListModel<SharedVec, i32, fn(&i32) -> i32>> =
        SortedListModel::new(mapped, asc);
    let keep_tens_even: Pred = |x| (x / 10) % 2 == 0;
    let filtered: Rc<
        FilteredListModel<SortedListModel<MappedListModel<SharedVec, i32, fn(&i32) -> i32>>, Pred>,
    > = Rc::new(FilteredListModel::new(sorted, keep_tens_even));
    assert_eq!(
        full_sweep(&*filtered),
        vec![20],
        "projected 10,20,30; tens-even -> 20"
    );

    let (seed, val) = value_capture(&filtered);
    let plain = Capture::new(&*filtered);

    driver.update(0, 4); // 1 -> 4: mapped 10->40, Sorted to end, Filter keeps 40

    assert_triple(
        "3-deep Filtered<Sorted<Mapped>> Reset propagation",
        &plain,
        // Sorted now emits Updated (content change) then Moved. Through Filtered:
        // the Updated flips this row's membership (10 not-kept -> 40 kept) => one
        // Reset; the Moved routes through the wildcard => a second Reset. Both
        // rebuild to the same final kept view, so [Reset, Reset] is correct.
        &[ListChange::Reset, ListChange::Reset],
        &*filtered,
        &[20, 40],
        &seed,
        &val,
    );
}

// ===========================================================================
// GAP 14 — 3-DEEP Sorted<Filtered<Sorted>> threaded passer insert
//          (filtered/sorted).
//
// Sorted<Filtered<Sorted>>([3,1,4,2] asc, keep even, then desc): inner sorted
// [1,2,3,4] -> filter even [2,4] -> outer desc [4,2]. push(6): even, threads
// inner-Sorted-Inserted -> Filtered-Inserted -> outer-Sorted relocates to desc
// front (start:0). render [6,4,2]. push(5): odd, swallowed by middle Filtered
// -> NO outer.
//
// kills_mutant: Inner Sorted shift += len zeroed. Filtered swallow removed
// (phantom into outer Sorted). Outer Sorted tie-break flip.
// ===========================================================================
#[test]
fn three_deep_sorted_filtered_sorted_threaded_insert_and_swallow() {
    let src = SharedVec::from(vec![3, 1, 4, 2]);
    let driver = src.clone();
    let inner_sorted: SortedListModel<SharedVec> = SortedListModel::new(src, asc);
    let keep_even: Pred = |x| x % 2 == 0;
    let middle_filtered: FilteredListModel<SortedListModel<SharedVec>, Pred> =
        FilteredListModel::new(inner_sorted, keep_even);
    let outer_sorted: Rc<SortedListModel<FilteredListModel<SortedListModel<SharedVec>, Pred>>> =
        Rc::new(SortedListModel::new(middle_filtered, desc));
    assert_eq!(full_sweep(&*outer_sorted), vec![4, 2], "evens, desc");

    // --- push(6): even passer threads all three layers; lands at desc front.
    {
        let (seed, val) = value_capture(&outer_sorted);
        let plain = Capture::new(&*outer_sorted);
        driver.push(6);
        assert_triple(
            "3-deep Sorted<Filtered<Sorted>> passer push(6)",
            &plain,
            &[ListChange::Inserted { start: 0, len: 1 }],
            &*outer_sorted,
            &[6, 4, 2],
            &seed,
            &val,
        );
    }

    // --- push(5): odd, swallowed by the MIDDLE Filtered -> NO outer event.
    {
        let plain = Capture::new(&*outer_sorted);
        driver.push(5);
        assert!(
            plain.changes().is_empty(),
            "odd 5 swallowed by middle Filtered -> outer Sorted silent; got {:?}",
            plain.changes()
        );
        assert_eq!(full_sweep(&*outer_sorted), vec![6, 4, 2], "view unchanged");
    }
}

// ===========================================================================
// GAP 15 — Filtered<Filtered> stacked predicates: passes-both vs inner-only vs
//          outer-only (filtered.rs).
//
// Filtered<Filtered>([1..=9], inner keep>2, outer keep<8) -> [3,4,5,6,7].
// push(6): passes both -> outer Inserted. push(1): fails inner -> no event.
// push(9): passes inner, fails outer -> NO outer event.
//
// kills_mutant: Inner Filtered Inserted not re-tested by outer predicate
// (phantom outer Inserted for an inner-only passer).
// ===========================================================================
#[test]
fn filtered_over_filtered_stacked_predicate_membership() {
    let src = SharedVec::from(vec![1, 2, 3, 4, 5, 6, 7, 8, 9]);
    let driver = src.clone();
    let keep_gt2: Pred = |x| *x > 2;
    let inner: FilteredListModel<SharedVec, Pred> = FilteredListModel::new(src, keep_gt2);
    let keep_lt8: Pred = |x| *x < 8;
    let outer: Rc<FilteredListModel<FilteredListModel<SharedVec, Pred>, Pred>> =
        Rc::new(FilteredListModel::new(inner, keep_lt8));
    assert_eq!(full_sweep(&*outer), vec![3, 4, 5, 6, 7], ">2 AND <8");

    // push(6): passes inner (>2) AND outer (<8) -> outer Inserted at the end.
    {
        let (seed, val) = value_capture(&outer);
        let plain = Capture::new(&*outer);
        driver.push(6);
        assert_triple(
            "Filtered<Filtered> passes both push(6)",
            &plain,
            &[ListChange::Inserted { start: 5, len: 1 }],
            &*outer,
            &[3, 4, 5, 6, 7, 6],
            &seed,
            &val,
        );
    }

    // push(1): fails inner (>2) -> inner swallows -> NO outer event.
    {
        let plain = Capture::new(&*outer);
        driver.push(1);
        assert!(
            plain.changes().is_empty(),
            "1 fails inner predicate -> no outer event; got {:?}",
            plain.changes()
        );
    }

    // push(9): passes inner (>2) -> inner Inserted -> outer re-tests <8 -> FAILS
    // -> outer swallows. NO outer event (this is the inner-only-passer case).
    {
        let plain = Capture::new(&*outer);
        driver.push(9);
        assert!(
            plain.changes().is_empty(),
            "9 passes inner but fails outer (<8) -> outer must re-test and swallow; \
             a mutant that forwards the inner Inserted blindly emits a phantom -> RED. got {:?}",
            plain.changes()
        );
        assert_eq!(
            full_sweep(&*outer),
            vec![3, 4, 5, 6, 7, 6],
            "outer view unchanged by the inner-only passer"
        );
    }
}

// ===========================================================================
// GAP 16 — Mapped<Sorted> from==to Updated (sort position unchanged)
//          forwarded verbatim (sorted.rs:296-353 via Mapped).
//
// Mapped<Sorted>([10,20,30] asc, map to_string). Inner Updated idx1 (20->25):
// still sorts at middle -> Sorted Updated{1,1} (from==to) -> Mapped forwards
// verbatim. render ["10","25","30"].
//
// kills_mutant: Sorted from==to branch emitting Moved{n,n} instead of Updated.
// Mapped Updated-forward dropped.
// ===========================================================================
#[test]
fn mapped_over_sorted_from_eq_to_updated_verbatim() {
    let src = SharedVec::from(vec![10, 20, 30]);
    let driver = src.clone();
    let sorted: Asc = SortedListModel::new(src, asc);
    let to_string: fn(&i32) -> String = |x| x.to_string();
    let mapped: Rc<MappedListModel<Asc, String, fn(&i32) -> String>> =
        Rc::new(MappedListModel::new(sorted, to_string));
    assert_eq!(
        full_sweep(&*mapped),
        vec!["10".to_string(), "20".into(), "30".into()]
    );

    let plain = Capture::new(&*mapped);

    driver.update(1, 25); // 20 -> 25: stays middle => Sorted Updated{1,1} (from==to)

    assert_eq!(
        plain.changes(),
        vec![ListChange::Updated { start: 1, len: 1 }],
        "Sorted from==to emits Updated (NOT Moved{{n,n}}); Mapped forwards verbatim"
    );
    assert_eq!(
        full_sweep(&*mapped),
        vec!["10".to_string(), "25".into(), "30".into()]
    );
}

// ===========================================================================
// GAP 17 — Filtered<Sorted> touched.is_empty no-op: an inner Updated of a row
//          DROPPED by the filter that STAYS dropped (filtered.rs:230-259).
//
// Filtered<Sorted>([10,21,30] keep-even) -> sorted [10,21,30] kept [10,30].
// Inner Updated idx1 (21->23): both odd (dropped, stays dropped) -> Sorted may
// relocate the dropped row, but Filtered's before==after with no kept entry
// touched -> NO-OP (no outer event). render unchanged [10,30].
//
// kills_mutant: Filtered touched.is_empty branch removed (index touched[0] on
// empty -> panic, or phantom Updated). Sorted relocating a dropped row still
// produces no outer event.
// ===========================================================================
#[test]
fn filtered_over_sorted_dropped_row_update_is_noop() {
    let src = SharedVec::from(vec![10, 21, 30]);
    let driver = src.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let sorted: Asc = SortedListModel::new(src, asc);
    let filtered: Rc<FilteredListModel<Asc, Pred>> =
        Rc::new(FilteredListModel::new(sorted, keep_even));
    assert_eq!(full_sweep(&*filtered), vec![10, 30], "evens only");

    let plain = Capture::new(&*filtered);

    driver.update(1, 23); // 21 -> 23: both odd, dropped stays dropped

    assert!(
        plain.changes().is_empty(),
        "an Updated of a still-dropped row produces NO outer event (touched empty no-op); \
         got {:?}",
        plain.changes()
    );
    assert_eq!(full_sweep(&*filtered), vec![10, 30], "view unchanged");
}

// ===========================================================================
// GAP 18 — Sorted<Mapped> equal-key stability via a value-collapsing inner
//          (sorted.rs:170-188 stable_insert_pos through a projecting inner).
//
// Sorted<Mapped>([15,12,18] map x/10 => all key 1) ordered by projected key.
// All three collapse to key 1, so DD-40b stability must preserve INSERTION
// order among equal projected keys: sweep == push order of the raw values'
// projections. Insert more key-1 rows and assert the rendered order is the
// insertion order.
//
// kills_mutant: stable_insert_pos Equal arm -> Greater/Equal (equal-key order
// reversed/unstable). Mapped projection not applied (distinct raw keys hide the
// path).
// ===========================================================================
#[test]
fn sorted_over_mapped_equal_projected_key_is_stable() {
    // Map x -> x/10: 15,12,18 -> all 1. The Sorted layer orders by the PROJECTED
    // value, so all are equal-key; stability => insertion order preserved.
    let src = SharedVec::from(vec![15, 12, 18]);
    let driver = src.clone();
    let div10: fn(&i32) -> i32 = |x| x / 10;
    let mapped: MappedListModel<SharedVec, i32, fn(&i32) -> i32> = MappedListModel::new(src, div10);
    let sorted: Rc<SortedListModel<MappedListModel<SharedVec, i32, fn(&i32) -> i32>>> =
        Rc::new(SortedListModel::new(mapped, asc));
    // All project to 1; insertion order 15,12,18 preserved.
    assert_eq!(
        full_sweep(&*sorted),
        vec![1, 1, 1],
        "all projected to key 1"
    );

    // To OBSERVE stability (which raw row sits where), capture each insert's
    // landing index. Push more key-1 rows (17, 11) and assert each lands at the
    // END of the equal-key run (stable insert-after), never reordering.
    let plain = Capture::new(&*sorted);
    driver.push(17); // -> projected 1; must land AFTER the existing run (index 3)
    driver.push(11); // -> projected 1; must land at index 4
    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Inserted { start: 3, len: 1 },
            ListChange::Inserted { start: 4, len: 1 },
        ],
        "equal projected keys insert AFTER the existing run (stable_insert_pos Equal->insert-after)"
    );
    assert_eq!(full_sweep(&*sorted), vec![1, 1, 1, 1, 1]);

    // Stability proof via a DISTINCT projected key that must interleave by key
    // while preserving insertion order within each key. Map collapses tens, so
    // push raw 5 (->0) and raw 25 (->2): 0 sorts before the 1-run, 2 after.
    let plain2 = Capture::new(&*sorted);
    driver.push(5); // -> 0: sorts to the FRONT (index 0)
    driver.push(25); // -> 2: sorts to the BACK (index 6)
    assert_eq!(
        plain2.changes(),
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 6, len: 1 },
        ],
        "distinct projected keys sort by key around the stable equal-key run"
    );
    assert_eq!(full_sweep(&*sorted), vec![0, 1, 1, 1, 1, 1, 2]);
}

// ===========================================================================
// GAP 19 — 3-DEEP Mapped<Chained<Sorted, Filtered>> Reset propagation
//          (mapped/chained).
//
// Mapped<Chained<Sorted, Filtered>>: an m2(Filtered) boundary-crossing update
// => Filtered Reset => Chained forwards the m2 Reset verbatim (Reset needs no
// offset) => Mapped Reset. The deepest Reset path with BOTH chained halves as
// proxies.
//
// kills_mutant: Chained Reset arm accidentally offsetting. Mapped Reset-drop.
// ===========================================================================
#[test]
fn three_deep_mapped_chained_sorted_filtered_reset() {
    // m1 = Sorted([5,1,3] asc) -> [1,3,5]
    let src1 = SharedVec::from(vec![5, 1, 3]);
    let m1: Rc<Asc> = Rc::new(SortedListModel::new(src1, asc));
    // m2 = Filtered([10,20,30] keep-even) -> [10,20,30]
    let src2 = SharedVec::from(vec![10, 20, 30]);
    let driver2 = src2.clone();
    let keep_even: Pred = |x| x % 2 == 0;
    let m2: Rc<FilteredListModel<SharedVec, Pred>> =
        Rc::new(FilteredListModel::new(src2, keep_even));

    let chained: ChainedListModel<Asc, FilteredListModel<SharedVec, Pred>> =
        ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
    let times10: fn(&i32) -> i32 = |x| x * 10;
    let mapped: Rc<
        MappedListModel<
            ChainedListModel<Asc, FilteredListModel<SharedVec, Pred>>,
            i32,
            fn(&i32) -> i32,
        >,
    > = Rc::new(MappedListModel::new(chained, times10));
    // projected: [1,3,5,10,20,30] * 10 = [10,30,50,100,200,300]
    assert_eq!(
        full_sweep(&*mapped),
        vec![10, 30, 50, 100, 200, 300],
        "Sorted-half ++ Filtered-half, then *10"
    );

    let (seed, val) = value_capture(&mapped);
    let plain = Capture::new(&*mapped);

    // m2 (Filtered) boundary-cross: inner idx1 (20->21) leaves the filter ->
    // Filtered Reset -> Chained forwards m2 Reset verbatim (NO offset) -> Mapped
    // Reset. New m2 survivors [10,30]; chained [1,3,5,10,30]; mapped *10.
    driver2.update(1, 21);

    assert_triple(
        "3-deep Mapped<Chained<Sorted,Filtered>> Reset",
        &plain,
        &[ListChange::Reset],
        &*mapped,
        &[10, 30, 50, 100, 300],
        &seed,
        &val,
    );
}

// ===========================================================================
// GAP 20 — Chained aliased IDENTICAL halves (THEORETICAL, documents dual-fire).
//
// Chained::new(Rc::clone(&m), Rc::clone(&m)) with the SAME VecModel as both
// halves. len == 2*m.len(); render == m ++ m. A single push fires BOTH
// listeners => two outer events (verbatim m1-forward + offset m2). Documents
// the semantics so a future subscription-dedup refactor is caught.
//
// kills_mutant: a mutant subscribing only one half (one event).
// ===========================================================================
#[test]
fn chained_aliased_identical_halves_dual_fire() {
    let m = Rc::new(VecModel::from(vec![1, 2]));
    let chained: Rc<ChainedListModel<VecModel<i32>, VecModel<i32>>> =
        Rc::new(ChainedListModel::new(Rc::clone(&m), Rc::clone(&m)));
    assert_eq!(chained.len(), 4, "len is 2 * m.len()");
    assert_eq!(full_sweep(&*chained), vec![1, 2, 1, 2], "m ++ m");

    let (seed, val) = value_capture(&chained);
    let plain = Capture::new(&*chained);

    // ONE push on the shared backing fires BOTH chained listeners: the m1-half
    // forward (verbatim, Inserted{2}) and the m2-half (offset by live m1.len(),
    // which is now 3 after the push -> Inserted{5}). The order is the
    // registration order (m1 first, then m2).
    m.push(3);

    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Inserted { start: 2, len: 1 },
            ListChange::Inserted { start: 5, len: 1 },
        ],
        "aliased halves: ONE push fires BOTH listeners -> two outer Inserted events"
    );
    assert_eq!(full_sweep(&*chained), vec![1, 2, 3, 1, 2, 3]);
    assert_eq!(
        replay(seed, &val.captured()),
        full_sweep(&*chained),
        "replay reconstructs the dual-fire stream"
    );
}
