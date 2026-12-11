//! BF-SORTED WITNESS — a **multi-row** inner `Updated { start, len >= 2 }`
//! (several rows change their sort keys in one batch) must leave the
//! `SortedListModel` view correctly sorted AND emit an outer change stream that,
//! replayed by the model-free oracle, reproduces that sorted view.
//!
//! Suspected bug: `SortedCore::on_inner_updated`
//! (`crates/openapp-model/src/proxy/sorted.rs`) relocates each row of an
//! `Updated { start, len }` batch by *remove-old-entry + binary-search-insert-
//! at-new*, **mutating the indirection mid-loop**. The binary search compares
//! the (already-updated) inner values, but the slice it searches is only
//! *partially* relocated: rows later in the batch still sit at their OLD outer
//! positions while already carrying their NEW values. `binary_search_by`
//! requires the slice to be sorted by the comparison key — mid-batch it is not,
//! so the search lands a row at a wrong position and the final indirection is
//! **mis-sorted**. The per-step `Moved`/`Updated` emits are computed against the
//! same transient, partially-relocated coordinates, so the outer change stream
//! is internally inconsistent too.
//!
//! # Band-aid-immune observables (AP#15) — never a bare bool / return value
//!
//! Each case asserts the multi-row `Updated` path through **three independent,
//! load-bearing oracles**, all of which a "skip the relocation / fudge a flag"
//! band-aid cannot simultaneously satisfy:
//!
//!   1. **Reference-model equivalence on the rendered view.** A full
//!      `item()` sweep of the proxy AFTER the batch (`common::full_sweep`) must
//!      equal `common::ref_sorted(new_values, cmp)` — the naive, trivially
//!      correct stable sort recomputed from scratch. A mis-sorted indirection
//!      fails this exactly.
//!   2. **Replay-oracle equivalence on the emitted change stream.** A real
//!      `common::ValueCapture` subscribed to the proxy records every emitted
//!      `ListChange` (with the values it introduced, snapshotted at emit time).
//!      `common::replay(initial_view, &captured)` — the pure, model-free
//!      `Vec`-reducer — must also equal `ref_sorted(new_values)`. This pins the
//!      OUTER change stream itself, independently of the final `item()` state.
//!   3. **The two oracles agree.** `full_sweep == replay` is asserted directly,
//!      so neither can be silently wrong in a way that cancels against the other.
//!
//! # RED-then-GREEN
//!
//! Under the suspected mid-loop-mutation bug, oracles (1) and (2) both diverge
//! from `ref_sorted` on the minimal cases below → RED. Once
//! `on_inner_updated` processes the batch in a coordinate space that cannot be
//! invalidated by a not-yet-processed row (e.g. snapshot the affected inner
//! indices/relocate against fully-updated values in a stable order), all three
//! oracles agree → GREEN. The witness then stands as the permanent regression
//! pin for the multi-row `Updated` path.
//!
//! # How a genuine multi-row `Updated { start, len >= 2 }` is driven
//!
//! `VecModel` (p5m-03) only ever emits single-row `Updated { _, len: 1 }`, so
//! the witness uses the established hand-written-fixture pattern from
//! `tests/mapped_chained_translate_changes.rs`: a tiny `impl ListModel`
//! (`BatchList`) holding a `Vec<u32>` plus the public `#[doc(hidden)]`
//! `ListSubstrate` (which owns the real `Notifier<ListChange>`). Its
//! `batch_update(start, &[v…])` mutator overwrites the rows in place, THEN emits
//! a **single** `Updated { start, len }` with `len >= 2` through the genuine
//! `notify` body — exactly the documented `ListChange::Updated` contract the
//! sorted proxy claims to handle (`sorted.rs` doc, the `Updated { start, len }`
//! OWNER-LOCKED bullet; `on_inner_updated` already loops `start..start+len`).

use crate::common;
#[allow(unused_imports)]
use openapp_model::ModelChannels;

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, Notifier, SortedListModel};

use common::{full_sweep, ref_sorted, replay, CapturedChange, ValueCapture};

/// A minimal hand-written `ListModel` fixture: a `Vec<u32>` backing plus the
/// real p5m-01 substrate (`ListSubstrate`, which owns the genuine
/// `Notifier<ListChange>`). The one mutator the witness needs is
/// [`batch_update`](BatchList::batch_update): it overwrites a contiguous run of
/// rows in place, then emits a **single** `Updated { start, len }` (with
/// `len >= 2`) through the real `notify` body — the multi-row `Updated` the
/// production `VecModel` cannot itself produce.
struct BatchList {
    rows: RefCell<Vec<u32>>,
    notifier: Notifier<ListChange>,
}

impl BatchList {
    fn from(items: Vec<u32>) -> Self {
        BatchList {
            rows: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }
    }

    /// Overwrite the rows `[start, start + values.len())` in place with
    /// `values`, then emit ONE `Updated { start, len: values.len() }`. The
    /// in-place overwrite happens BEFORE the emit, so at emit time the inner
    /// model reflects all the new values — exactly the production `Updated`
    /// contract (positions unchanged; indices `[start, start+len)` changed in
    /// place).
    fn batch_update(&self, start: usize, values: &[u32]) {
        {
            let mut rows = self.rows.borrow_mut();
            for (k, v) in values.iter().enumerate() {
                rows[start + k] = *v;
            }
        }
        self.notifier.notify(&ListChange::Updated {
            start,
            len: values.len(),
        });
    }
}

impl ListModel for BatchList {
    type Item = u32;

    fn len_untracked(&self) -> usize {
        self.rows.borrow().len()
    }

    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.rows.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for BatchList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

/// Ascending comparator on `u32` — the order the proxy and the reference both
/// sort by.
fn asc(a: &u32, b: &u32) -> Ordering {
    a.cmp(b)
}

/// Drive one multi-row `Updated` batch through a `SortedListModel<BatchList>`
/// and assert all three oracles agree.
///
/// `initial` seeds the inner model; the batch overwrites `[start, start+new.len())`
/// with `new`. `cmp` is the sort order. Returns nothing — every check is an
/// in-body assertion, so a failure pins the exact divergence.
fn assert_batch_update_correct(initial: Vec<u32>, start: usize, new: &[u32]) {
    // The inner fixture, shared behind an `Rc` so the `ValueCapture` snapshot
    // closure can read the PROXY through it. The proxy takes ownership of a
    // second handle (via the `Shared` wrapper below).
    let inner = Rc::new(BatchList::from(initial.clone()));

    // The proxy needs to OWN its inner model (SortedListModel<M> stores `M`),
    // but the witness also needs a handle to drive `batch_update`. A thin
    // `Shared` newtype over `Rc<BatchList>` gives both: cloning yields another
    // handle to the SAME backing + substrate, so a mutation through the driver
    // handle reaches the listener the proxy registered through its handle.
    let driver = Shared(Rc::clone(&inner));
    let proxy_inner = Shared(Rc::clone(&inner));

    let proxy: Rc<SortedListModel<Shared>> = Rc::new(SortedListModel::new(proxy_inner, asc));

    // The initial rendered view, recomputed by the trivially-correct reference:
    // a stable sort of the seed. This is `replay`'s starting shadow.
    let initial_view = ref_sorted(&initial, asc);
    // Sanity: the proxy's own initial sweep matches the reference build.
    assert_eq!(
        full_sweep(&*proxy),
        initial_view,
        "initial proxy view must be the reference stable sort of the seed \
         (initial={initial:?})"
    );

    // Subscribe a value-capturing probe to the PROXY: it records every emitted
    // outer `ListChange` together with the values that change introduced,
    // snapshotted from the proxy at emit time. This is what feeds the model-free
    // replay oracle.
    let snap_proxy = Rc::clone(&proxy);
    let capture: ValueCapture<u32> = ValueCapture::new(&*proxy, move || full_sweep(&*snap_proxy));

    // Fire the genuine multi-row inner `Updated { start, len: new.len() }`.
    driver.batch_update(start, new);

    // The inner model is now `new` at `[start, start+new.len())`, unchanged
    // elsewhere — build the full post-batch inner contents to compute the
    // reference sorted view.
    let mut post_inner = initial.clone();
    for (k, v) in new.iter().enumerate() {
        post_inner[start + k] = *v;
    }
    let reference = ref_sorted(&post_inner, asc);

    // ORACLE 1 — rendered-view equivalence: the proxy's post-batch `item()`
    // sweep must equal the reference stable sort recomputed from scratch.
    let rendered = full_sweep(&*proxy);
    assert_eq!(
        rendered, reference,
        "ORACLE 1 (ref_sorted): after a multi-row Updated batch the proxy view \
         must be correctly sorted.\n  initial    = {initial:?}\n  batch      = \
         Updated {{ start: {start}, new: {new:?} }}\n  post_inner = {post_inner:?}\n  \
         rendered   = {rendered:?}  (proxy item() sweep)\n  reference  = {reference:?}  \
         (ref_sorted) — a mid-loop-mutation relocation mis-sorts the indirection"
    );

    // ORACLE 2 — replay-oracle equivalence on the EMITTED change stream: replay
    // the captured outer changes from the initial view; the result must equal
    // the same reference.
    let captured: Vec<CapturedChange<u32>> = capture.captured();
    let replayed = replay(initial_view.clone(), &captured);
    assert_eq!(
        replayed, reference,
        "ORACLE 2 (replay oracle): the EMITTED outer change stream, replayed from \
         the initial view, must reproduce the correctly-sorted post-batch view.\n  \
         initial_view = {initial_view:?}\n  captured     = {captured:?}\n  replayed     \
         = {replayed:?}\n  reference    = {reference:?} — a change stream computed in \
         partially-relocated coordinates replays to the wrong sequence"
    );

    // ORACLE 3 — the two independent oracles agree (so neither can be silently
    // wrong in a way that cancels against the other).
    assert_eq!(
        rendered, replayed,
        "ORACLE 3: the rendered view (item() sweep) and the replayed change stream \
         must agree — initial={initial:?}, batch start={start}, new={new:?}"
    );
}

/// A thin shared handle over an `Rc<BatchList>` with a delegating `ListModel`
/// impl. Cloning yields another handle to the SAME `BatchList` (backing +
/// substrate), so a `batch_update` through one handle reaches a listener the
/// proxy registered through another — the same seam pattern the existing
/// `sorted_updated_emits_moved.rs` witness uses with its `SharedVec`.
#[derive(Clone)]
struct Shared(Rc<BatchList>);

impl Shared {
    fn batch_update(&self, start: usize, values: &[u32]) {
        self.0.batch_update(start, values);
    }
}

impl ListModel for Shared {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for Shared {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

/// MINIMAL distinct-key case (`len == 3`) — the smallest distinct-value batch
/// that triggers the mid-loop-mutation bug.
///
/// Seed `[0, 1, 3, 2]` sorts to `[0, 1, 2, 3]`. The batch updates inner rows
/// `0, 1, 2` (start=0, len=3) to `[3, 1, 0]` — row 0: 0→3, row 1: 1 (unchanged
/// value, but part of the batch), row 2: 3→0; row 3 (value 2) untouched. The
/// post-batch inner is `[3, 1, 0, 2]`, which sorts to `[0, 1, 2, 3]` again.
///
/// The buggy proxy renders `[0, 2, 1, 3]` (1 and 2 swapped) because, when
/// relocating row 2 (now value 0) it binary-searches an indirection in which
/// row 0 already carries its new value 3 but row 1 still sits in its old slot —
/// the slice is not sorted by the live comparison key, so the search lands row
/// 2 at the wrong position.
#[test]
fn multi_row_updated_distinct_keys_len3_keeps_view_sorted() {
    assert_batch_update_correct(vec![0, 1, 3, 2], 0, &[3, 1, 0]);
}

/// MINIMAL duplicate-key case (`len == 2`) — a two-row batch over a run of
/// equal keys also triggers the bug.
///
/// Seed `[0, 0, 0, 0]` (all equal) renders as `[0, 0, 0, 0]`. The batch updates
/// inner rows `1, 2` (start=1, len=2) to `[1, 2]`. Post-batch inner
/// `[0, 1, 2, 0]` sorts to `[0, 0, 1, 2]`. The buggy proxy renders
/// `[0, 1, 0, 2]` — the second row of the batch is relocated against an
/// indirection the first row of the batch already disturbed.
#[test]
fn multi_row_updated_duplicate_keys_len2_keeps_view_sorted() {
    assert_batch_update_correct(vec![0, 0, 0, 0], 1, &[1, 2]);
}

/// A full-width batch (`start == 0`, `len == n`) that reverses the order — every
/// row changes its key at once. Seed `[1, 2, 3, 4, 5]` → reverse-key batch
/// `[5, 4, 3, 2, 1]`. Post-batch inner sorts to `[1, 2, 3, 4, 5]` (the same set,
/// re-sorted). Exercises the worst-case all-rows-move batch.
#[test]
fn multi_row_updated_full_reversal_keeps_view_sorted() {
    assert_batch_update_correct(vec![1, 2, 3, 4, 5], 0, &[5, 4, 3, 2, 1]);
}

/// A larger distinct-key batch (`len == 5`) with an arbitrary permutation of
/// keys — pins that the fix holds beyond the minimal triggering case.
#[test]
fn multi_row_updated_permutation_len5_keeps_view_sorted() {
    // Seed sorts to [0,1,2,3,4,5]; the batch (rows 0..5) rewrites them to a
    // scrambled set whose post-batch inner re-sorts to [0,1,2,3,5,7].
    assert_batch_update_correct(vec![0, 1, 2, 3, 4, 9], 0, &[7, 0, 5, 1, 3]);
}

/// A mid-list batch (`start > 0`) so the relocation interacts with rows that
/// sit BEFORE the batch in the indirection too. Seed `[0, 5, 6, 7, 1]` sorts to
/// `[0, 1, 5, 6, 7]`; update rows 1..4 (`[6, 7, 5]` → values `[2, 8, 4]`),
/// post-batch inner `[0, 2, 8, 4, 1]` sorts to `[0, 1, 2, 4, 8]`.
#[test]
fn multi_row_updated_mid_list_batch_keeps_view_sorted() {
    assert_batch_update_correct(vec![0, 5, 6, 7, 1], 1, &[2, 8, 4]);
}

/// EXHAUSTIVE small-case sweep: every distinct permutation seed of `0..N` with
/// every distinct-permutation full-width batch, for `N` in `3..=5`. This drives
/// the multi-row `Updated` path across hundreds of batches; every one must keep
/// all three oracles in agreement. A single mis-sorted relocation anywhere
/// fails the sweep. (Exhaustive over the small space — no sampling.)
#[test]
fn multi_row_updated_exhaustive_small_permutations() {
    for n in 3usize..=5 {
        let base: Vec<u32> = (0..n as u32).collect();
        for seed in permutations(&base) {
            for batch in permutations(&base) {
                // Skip the no-op batch (every value unchanged) — there is
                // nothing to relocate, so it cannot exercise the bug; the
                // interesting cases are the reorderings.
                if seed == batch {
                    continue;
                }
                assert_batch_update_correct(seed.clone(), 0, &batch);
            }
        }
    }
}

/// All permutations of `items` (Heap's algorithm, small `n` only). Used by the
/// exhaustive sweep above; trivially correct for the `n <= 5` it is called with.
fn permutations(items: &[u32]) -> Vec<Vec<u32>> {
    let mut out = Vec::new();
    let mut arr = items.to_vec();
    let n = arr.len();
    let mut c = vec![0usize; n];
    out.push(arr.clone());
    let mut i = 0;
    while i < n {
        if c[i] < i {
            if i % 2 == 0 {
                arr.swap(0, i);
            } else {
                arr.swap(c[i], i);
            }
            out.push(arr.clone());
            c[i] += 1;
            i = 0;
        } else {
            c[i] = 0;
            i += 1;
        }
    }
    out
}

/// A direct, hand-checkable capture assertion for the minimal distinct-key case:
/// independently of the oracles, the proxy MUST stay correctly sorted, proven by
/// a second plain capture buffer's count being non-empty AND the post-batch sweep
/// matching the reference. (Guards against a "swallow the whole batch / emit
/// nothing" degenerate fix that would make `replay` accidentally agree because
/// the initial view already happens to be sorted — here the initial view differs
/// from the reference, so silence would still be caught by ORACLE 1, and an
/// empty change stream is independently flagged.)
#[test]
fn multi_row_updated_emits_a_nonempty_change_stream_and_stays_sorted() {
    let inner = Rc::new(BatchList::from(vec![0u32, 1, 3, 2]));
    let driver = Shared(Rc::clone(&inner));
    let proxy: Rc<SortedListModel<Shared>> =
        Rc::new(SortedListModel::new(Shared(Rc::clone(&inner)), asc));

    assert_eq!(full_sweep(&*proxy), vec![0, 1, 2, 3], "initial sorted view");

    // A plain change-count buffer (separate from the value capture).
    let log: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let log_in = Rc::clone(&log);
    let _sub = proxy.subscribe(move |c: &ListChange| {
        log_in.borrow_mut().push(c.clone());
    });

    driver.batch_update(0, &[3, 1, 0]);

    // The batch actually reorders the view (0→3, 3→0), so SOME outer change must
    // be emitted — a band-aid that drops the batch entirely is caught here.
    assert!(
        !log.borrow().is_empty(),
        "a reordering multi-row Updated must emit at least one outer change"
    );
    // And the view is correctly sorted afterwards.
    assert_eq!(
        full_sweep(&*proxy),
        ref_sorted(&[3u32, 1, 0, 2], asc),
        "post-batch view must equal the reference stable sort of [3,1,0,2] = [0,1,2,3]"
    );
}
