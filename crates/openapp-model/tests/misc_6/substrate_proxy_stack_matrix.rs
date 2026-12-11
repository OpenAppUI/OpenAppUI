//! SUBSTRATE GAP WITNESSES — the PROXY-STACK MATRIX (composition).
//!
//! Task: "build the proxy-stack matrix (every proxy pair × the five inner
//! changes, asserting outer stream + `item()` via the replay oracle)."
//!
//! For every 2-deep proxy nesting `Outer<Inner<SharedVec>>` (and the
//! `Chained` participations), drive the FIVE inner-change kinds against the
//! shared source `VecModel` —
//!   1. push      → `ListChange::Inserted` (at the tail)
//!   2. insert    → `ListChange::Inserted` (at an interior index)
//!   3. update    → `ListChange::Updated`  (in place; Sorted may re-emit Moved)
//!   4. remove    → `ListChange::Removed`
//!   5. clear     → `ListChange::Removed { 0, old_len }` (the composable whole)
//!
//! After EACH operation we assert the band-aid-immune replay-oracle invariant
//! from `tests/common/mod.rs`:
//!
//!     replay(initial_snapshot, &outer_captured_stream) == full_sweep(outer)
//!
//! `ValueCapture` records the OUTER proxy's `CapturedChange` stream (each
//! `ListChange` paired with the values it introduced, snapshotted at emit
//! time); `replay` is the pure, model-free reducer; `full_sweep` is the
//! outer proxy's own `item()` sweep. The equality is the band-aid-immune proof
//! that EVERY translated event, through BOTH proxy layers, carries correct
//! `{start, len}` / `{from, to, len}` coordinates AND introduces the correct
//! values. A swallowed event leaves the replay short; a phantom event corrupts
//! it; a wrong offset diverges it — all RED. A proxy that merely returns a
//! correct `len()` cannot satisfy it (the full value-sweep is compared).
//!
//! This composes the p5m-40/41/42/43 proxies; it edits none of them.

// The nested proxy types (`Rc<FilteredListModel<SortedListModel<…>>>`, etc.) are
// spelled out DELIBERATELY so each nesting is pinned at the type level; that is
// the point of this matrix, so the `type_complexity` lint is silenced here.
#![allow(clippy::type_complexity)]

#[allow(unused_imports)]
use crate::common;

use std::cmp::Ordering;
use std::rc::Rc;

use common::{full_sweep, replay, CapturedChange, ValueCapture};
use openapp_model::{
    ChainedListModel, FilteredListModel, ListModel, MappedListModel, SortedListModel, VecModel,
};

// ---------------------------------------------------------------------------
// The shared source: a `Rc<VecModel<i32>>` behind a thin `ListModel`-delegating
// handle. Cloning yields another handle to the SAME `VecModel` (same data, same
// registry), so a proxy subscribes into the registry the witness drives. This
// is the `model.clone()` shared-handle of `MODEL_VIEW.md:303` (a legitimate
// custom `ListModel` backing — no test-only proxy hook).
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
    fn insert(&self, i: usize, v: i32) {
        self.0.insert(i, v);
    }
    fn update(&self, i: usize, v: i32) {
        self.0.update(i, v);
    }
    fn remove(&self, i: usize) -> i32 {
        self.0.remove(i)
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

/// Drive the FIVE inner-change kinds against `driver` (the shared source) and,
/// after EACH one, assert the replay oracle holds for `outer` (the OUTERMOST
/// proxy under test). `initial` is the outer proxy's full sweep captured BEFORE
/// the capture window opened (the replay's seed). `cap` is a live
/// `ValueCapture` subscribed on `outer`.
///
/// The op sequence is chosen so every inner op is in-bounds at apply time and
/// so the outer view is non-trivially churned (grow, interior-insert, update,
/// remove, then a whole-model clear).
fn drive_five_changes_and_assert_replay<P>(
    label: &str,
    driver: &SharedVec,
    outer: &P,
    initial: Vec<i32>,
    cap: &ValueCapture<i32>,
) where
    P: ListModel<Item = i32>,
{
    // A closure to assert the oracle at a step, with a descriptive message.
    let assert_oracle = |step: &str, cap: &ValueCapture<i32>| {
        let stream: Vec<CapturedChange<i32>> = cap.captured();
        let replayed = replay(initial.clone(), &stream);
        let rendered = full_sweep(outer);
        assert_eq!(
            replayed,
            rendered,
            "[{label}] after `{step}`: replaying the captured OUTER stream must \
             reconstruct the outer proxy's live item() sweep\n  initial = {initial:?}\n  \
             replayed = {replayed:?}\n  rendered = {rendered:?}\n  stream_len = {}",
            stream.len()
        );
    };

    // 1. push (Inserted at tail).
    driver.push(101);
    assert_oracle("push(101)", cap);

    // 2. insert at an interior index (Inserted at index).
    let mid = driver.len() / 2;
    driver.insert(mid, 202);
    assert_oracle("insert(mid, 202)", cap);

    // 3. update an existing row in place (Updated; Sorted may translate to Moved).
    if driver.len() > 0 {
        driver.update(0, 303);
        assert_oracle("update(0, 303)", cap);
    }

    // 4. remove a row (Removed).
    if driver.len() > 0 {
        let _ = driver.remove(driver.len() - 1);
        assert_oracle("remove(last)", cap);
    }

    // 5. clear (Removed { 0, old_len } — the composable whole, NOT a Reset).
    driver.clear();
    assert_oracle("clear()", cap);

    // A final cross-check: the stream is non-trivially populated — the pipeline
    // actually propagated at least one translated event through both layers (not
    // a TOTAL silent swallow). The exact count varies by nesting (a Filtered
    // layer legitimately drops filtered-out inner changes, so it emits fewer
    // outer events than a verbatim layer); the load-bearing proof is the
    // per-step replay-oracle equality above, which already pins coordinate
    // correctness of every event that DID propagate. The `clear()` over a
    // non-empty composed view always emits, so the stream is never empty here.
    assert!(
        cap.count() >= 1,
        "[{label}] the proxy stack propagated at least one translated event \
         (a totally empty stream is a silent-swallow signature); stream len = {}",
        cap.count()
    );
}

// Closure type aliases for the proxies (so the nesting is pinned at the type
// level). All proxies project to `Item = i32` so they compose uniformly.
type Asc = SortedListModel<SharedVec>;
type Evens = FilteredListModel<SharedVec, fn(&i32) -> bool>;
type Times10 = MappedListModel<SharedVec, i32, fn(&i32) -> i32>;

fn ascending() -> impl FnMut(&i32, &i32) -> Ordering + 'static {
    |a: &i32, b: &i32| a.cmp(b)
}

// ===========================================================================
// PAIR MATRIX. Each test builds a distinct `Outer<Inner<SharedVec>>` nesting,
// subscribes a `ValueCapture` on the OUTERMOST proxy, captures the outer
// proxy's pre-window sweep as the replay seed, then drives the five inner
// changes. The replay oracle is asserted after every step.
// ===========================================================================

/// Build the outer `ValueCapture` against an `Rc<P>` so the snapshot closure can
/// read the live outer view from inside the listener, and return the seed + cap.
/// (Seeded so the capture window opens over a non-empty outer view, exercising
/// interior translation.)
fn setup_capture<P>(outer: &Rc<P>) -> (Vec<i32>, ValueCapture<i32>)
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

#[test]
fn pair_sorted_over_filtered() {
    // Sorted(Filtered(SharedVec)): keep evens, then sort ascending.
    let inner = SharedVec::from(vec![8, 2, 6, 4]);
    let driver = inner.clone();
    let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
    let filtered: Evens = FilteredListModel::new(inner, keeps_evens);
    let sorted: Rc<SortedListModel<Evens>> = Rc::new(SortedListModel::new(filtered, ascending()));
    let (seed, cap) = setup_capture(&sorted);
    drive_five_changes_and_assert_replay("Sorted<Filtered>", &driver, &*sorted, seed, &cap);
}

#[test]
fn pair_filtered_over_sorted() {
    // Filtered(Sorted(SharedVec)): sort ascending, then keep evens — the
    // documented MODEL_VIEW.md:303-305 pipeline.
    let inner = SharedVec::from(vec![5, 2, 8, 3, 6]);
    let driver = inner.clone();
    let sorted: Asc = SortedListModel::new(inner, ascending());
    let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
    let filtered: Rc<FilteredListModel<Asc, fn(&i32) -> bool>> =
        Rc::new(FilteredListModel::new(sorted, keeps_evens));
    let (seed, cap) = setup_capture(&filtered);
    drive_five_changes_and_assert_replay("Filtered<Sorted>", &driver, &*filtered, seed, &cap);
}

#[test]
fn pair_mapped_over_sorted() {
    // Mapped(Sorted(SharedVec)): sort ascending, then x*10 (verbatim re-emit).
    let inner = SharedVec::from(vec![3, 1, 2]);
    let driver = inner.clone();
    let sorted: Asc = SortedListModel::new(inner, ascending());
    let times10: fn(&i32) -> i32 = |x| x * 10;
    let mapped: Rc<MappedListModel<Asc, i32, fn(&i32) -> i32>> =
        Rc::new(MappedListModel::new(sorted, times10));
    let (seed, cap) = setup_capture(&mapped);
    drive_five_changes_and_assert_replay("Mapped<Sorted>", &driver, &*mapped, seed, &cap);
}

#[test]
fn pair_sorted_over_mapped() {
    // Sorted(Mapped(SharedVec)): x*10, then sort ascending.
    let inner = SharedVec::from(vec![3, 1, 2]);
    let driver = inner.clone();
    let times10: fn(&i32) -> i32 = |x| x * 10;
    let mapped: Times10 = MappedListModel::new(inner, times10);
    let sorted: Rc<SortedListModel<Times10>> = Rc::new(SortedListModel::new(mapped, ascending()));
    let (seed, cap) = setup_capture(&sorted);
    drive_five_changes_and_assert_replay("Sorted<Mapped>", &driver, &*sorted, seed, &cap);
}

#[test]
fn pair_filtered_over_mapped() {
    // Filtered(Mapped(SharedVec)): x*10, then keep multiples of 20 (i.e. inner
    // evens, after the *10 map).
    let inner = SharedVec::from(vec![1, 2, 3, 4]);
    let driver = inner.clone();
    let times10: fn(&i32) -> i32 = |x| x * 10;
    let mapped: Times10 = MappedListModel::new(inner, times10);
    let keeps_mult20: fn(&i32) -> bool = |x| x % 20 == 0;
    let filtered: Rc<FilteredListModel<Times10, fn(&i32) -> bool>> =
        Rc::new(FilteredListModel::new(mapped, keeps_mult20));
    let (seed, cap) = setup_capture(&filtered);
    drive_five_changes_and_assert_replay("Filtered<Mapped>", &driver, &*filtered, seed, &cap);
}

#[test]
fn pair_mapped_over_filtered() {
    // Mapped(Filtered(SharedVec)): keep evens, then x*10.
    let inner = SharedVec::from(vec![1, 2, 3, 4, 5, 6]);
    let driver = inner.clone();
    let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
    let filtered: Evens = FilteredListModel::new(inner, keeps_evens);
    let times10: fn(&i32) -> i32 = |x| x * 10;
    let mapped: Rc<MappedListModel<Evens, i32, fn(&i32) -> i32>> =
        Rc::new(MappedListModel::new(filtered, times10));
    let (seed, cap) = setup_capture(&mapped);
    drive_five_changes_and_assert_replay("Mapped<Filtered>", &driver, &*mapped, seed, &cap);
}

#[test]
fn pair_sorted_over_sorted() {
    // Sorted(Sorted(SharedVec)): a double ascending sort (idempotent order, but
    // the OUTER must still translate each inner Moved/Inserted into its OWN
    // sorted coordinates — the replay oracle pins that).
    let inner = SharedVec::from(vec![4, 1, 3, 2]);
    let driver = inner.clone();
    let sorted_in: Asc = SortedListModel::new(inner, ascending());
    let sorted_out: Rc<SortedListModel<Asc>> =
        Rc::new(SortedListModel::new(sorted_in, ascending()));
    let (seed, cap) = setup_capture(&sorted_out);
    drive_five_changes_and_assert_replay("Sorted<Sorted>", &driver, &*sorted_out, seed, &cap);
}

#[test]
fn pair_filtered_over_filtered() {
    // Filtered(Filtered(SharedVec)): keep > 0, then keep evens.
    let inner = SharedVec::from(vec![-2, 3, 4, -1, 6]);
    let driver = inner.clone();
    let positive: fn(&i32) -> bool = |x| *x > 0;
    let f_in: FilteredListModel<SharedVec, fn(&i32) -> bool> =
        FilteredListModel::new(inner, positive);
    let evens: fn(&i32) -> bool = |x| x % 2 == 0;
    let f_out: Rc<
        FilteredListModel<FilteredListModel<SharedVec, fn(&i32) -> bool>, fn(&i32) -> bool>,
    > = Rc::new(FilteredListModel::new(f_in, evens));
    let (seed, cap) = setup_capture(&f_out);
    drive_five_changes_and_assert_replay("Filtered<Filtered>", &driver, &*f_out, seed, &cap);
}

#[test]
fn pair_mapped_over_mapped() {
    // Mapped(Mapped(SharedVec)): x*10, then +1.
    let inner = SharedVec::from(vec![1, 2, 3]);
    let driver = inner.clone();
    let times10: fn(&i32) -> i32 = |x| x * 10;
    let m_in: Times10 = MappedListModel::new(inner, times10);
    let plus1: fn(&i32) -> i32 = |x| x + 1;
    let m_out: Rc<MappedListModel<Times10, i32, fn(&i32) -> i32>> =
        Rc::new(MappedListModel::new(m_in, plus1));
    let (seed, cap) = setup_capture(&m_out);
    drive_five_changes_and_assert_replay("Mapped<Mapped>", &driver, &*m_out, seed, &cap);
}

// --- Chained participations. Chained takes `Rc<M1>, Rc<M2>`. We drive the
//     FIRST half (m1) so its events forward VERBATIM, and (separately) the
//     SECOND half (m2) so its events are offset by m1.len() — both translated
//     through the OUTER chained registry and pinned by the replay oracle. ---

#[test]
fn pair_chained_drive_first_half() {
    // Chained(SharedVec_a ++ SharedVec_b). Drive `a` (the first half): every a
    // change forwards verbatim into the chained view at the same offset.
    let a = SharedVec::from(vec![10, 20]);
    let b = SharedVec::from(vec![30, 40, 50]);
    let driver_a = a.clone();
    let chained: Rc<ChainedListModel<SharedVec, SharedVec>> =
        Rc::new(ChainedListModel::new(Rc::new(a), Rc::new(b)));
    let (seed, cap) = setup_capture(&chained);
    drive_five_changes_and_assert_replay("Chained(drive a)", &driver_a, &*chained, seed, &cap);
}

#[test]
fn pair_chained_drive_second_half() {
    // Same chained shape, but drive `b` (the second half): every b change is
    // offset by the LIVE a.len() in the chained view. The replay oracle pins the
    // offset translation.
    let a = SharedVec::from(vec![10, 20, 30]);
    let b = SharedVec::from(vec![40, 50]);
    let driver_b = b.clone();
    let chained: Rc<ChainedListModel<SharedVec, SharedVec>> =
        Rc::new(ChainedListModel::new(Rc::new(a), Rc::new(b)));
    let (seed, cap) = setup_capture(&chained);
    drive_five_changes_and_assert_replay("Chained(drive b)", &driver_b, &*chained, seed, &cap);
}

#[test]
fn pair_sorted_over_chained() {
    // Sorted(Chained(a ++ b)): the chained concatenation, sorted ascending. Drive
    // the first half `a`; the chained layer forwards verbatim and the sort layer
    // re-positions — the replay oracle pins the composed coordinates.
    let a = SharedVec::from(vec![5, 1]);
    let b = SharedVec::from(vec![9, 3, 7]);
    let driver_a = a.clone();
    let chained: ChainedListModel<SharedVec, SharedVec> =
        ChainedListModel::new(Rc::new(a), Rc::new(b));
    let sorted: Rc<SortedListModel<ChainedListModel<SharedVec, SharedVec>>> =
        Rc::new(SortedListModel::new(chained, ascending()));
    let (seed, cap) = setup_capture(&sorted);
    drive_five_changes_and_assert_replay("Sorted<Chained>", &driver_a, &*sorted, seed, &cap);
}

#[test]
fn pair_filtered_over_chained() {
    // Filtered(Chained(a ++ b)): keep evens over the concatenation. Drive the
    // second half `b` so the offset-by-a.len translation AND the filter re-map
    // both run, pinned by the replay oracle.
    let a = SharedVec::from(vec![2, 4]);
    let b = SharedVec::from(vec![1, 6, 3, 8]);
    let driver_b = b.clone();
    let chained: ChainedListModel<SharedVec, SharedVec> =
        ChainedListModel::new(Rc::new(a), Rc::new(b));
    let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
    let filtered: Rc<FilteredListModel<ChainedListModel<SharedVec, SharedVec>, fn(&i32) -> bool>> =
        Rc::new(FilteredListModel::new(chained, keeps_evens));
    let (seed, cap) = setup_capture(&filtered);
    drive_five_changes_and_assert_replay("Filtered<Chained>", &driver_b, &*filtered, seed, &cap);
}

// A dedicated check that an `update` that CHANGES a key's sort position is
// translated correctly by Sorted at the OUTER layer (the inner Updated becomes
// an outer Moved). The replay oracle handles Moved; this test ensures the path
// is actually exercised (not just incidentally covered by the matrix).
#[test]
fn sorted_update_reorders_and_replays_as_moved() {
    let inner = SharedVec::from(vec![1, 2, 3, 4, 5]);
    let driver = inner.clone();
    let sorted: Rc<Asc> = Rc::new(SortedListModel::new(inner, ascending()));
    assert_eq!(full_sweep(&*sorted), vec![1, 2, 3, 4, 5]);

    let seed = full_sweep(&*sorted);
    let weak = Rc::downgrade(&sorted);
    let cap = ValueCapture::new(&*sorted, move || match weak.upgrade() {
        Some(p) => full_sweep(&*p),
        None => Vec::new(),
    });

    // Update inner index 0 (value 1) to 99 — in the sorted view it must move from
    // the front to the back. Sorted re-emits this as a Moved (or Removed+Inserted
    // pair, or a Reset downgrade); whatever it emits, the replay oracle must
    // reconstruct the live sweep.
    driver.update(0, 99);
    let stream = cap.captured();
    let replayed = replay(seed.clone(), &stream);
    let rendered = full_sweep(&*sorted);
    assert_eq!(
        rendered,
        vec![2, 3, 4, 5, 99],
        "the re-keyed row moved to its new sorted position"
    );
    assert_eq!(
        replayed, rendered,
        "the captured outer stream (Moved / Removed+Inserted / Reset) replays to the live sweep\n  \
         replayed = {replayed:?}\n  rendered = {rendered:?}"
    );

    // The buffer must be non-empty — the reorder produced a real event, not a
    // silent no-op (which would leave the view stale).
    assert!(
        !stream.is_empty(),
        "the reorder propagated at least one outer event"
    );
}
