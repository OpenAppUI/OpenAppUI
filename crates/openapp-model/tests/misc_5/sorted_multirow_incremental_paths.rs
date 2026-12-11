//! MTB-SORTED GAP WITNESSES — the **multi-row** incremental-translation paths of
//! `SortedListModel` that the production `VecModel` can never reach.
//!
//! `VecModel` (p5m-03) only ever emits SINGLE-row `Inserted`/`Removed`/`Updated`
//! (its `push`/`insert`/`remove`/`update` are `len: 1`, and the only multi-row
//! change it emits is `clear()` → `Removed { 0, n }`). Every existing sorted
//! witness therefore drives `len: 1`, leaving the multi-row branches of three
//! handlers structurally uncovered:
//!
//!   * `on_inner_inserted` (`src/proxy/sorted.rs:279-316`) — the `for offset in
//!     0..len` loop, the `*inner_idx += len` shift, the per-row stable-insert and
//!     per-row `Inserted{outer_pos,1}` emit. (gap-map entry #1)
//!   * `on_inner_removed` (`:329-367`) — the `inner_idx >= start && < end` window
//!     filter against SURVIVORS, the `*inner_idx -= len` survivor down-shift, the
//!     descending `.rev()` removal and one committed notification, when the removed
//!     inner rows scatter to NON-CONTIGUOUS, interleaved outer positions.
//!     (gap-map entry #2)
//!   * `on_inner_updated` (`:405-460`) — the `for inner_idx in start..end` loop
//!     with `len >= 2` where EARLIER relocations shift the coordinate space LATER
//!     relocations see (the multi-row batch path). (gap-map entry #5)
//!
//! To drive a genuine multi-row `Inserted`/`Removed`/`Updated` the witnesses use
//! the established hand-written-fixture seam from
//! `tests/mapped_chained_translate_changes.rs` and
//! `tests/sorted_multi_row_updated_batch.rs`: a tiny `impl ListModel` (`RunList`)
//! holding a `Vec<u32>` plus the public `#[doc(hidden)]` `ListSubstrate` (which
//! owns the real `Notifier<ListChange>`). Its `insert_run` / `remove_run` /
//! `update_run` mutators mutate the backing in place THEN emit ONE multi-row
//! `ListChange` through the genuine `notify` body — exactly the contract the
//! sorted handlers claim to honour. A `Shared` newtype over `Rc<RunList>` lets the
//! proxy OWN one handle while the witness drives mutations through a clone.
//!
//! # Band-aid-immune observables (AP#15) — never a bare bool / return value
//!
//! Each witness asserts through THREE independent, load-bearing oracles, none of
//! which a "skip the loop / fudge a flag" band-aid can simultaneously satisfy:
//!
//!   1. **A captured-change buffer** (real `subscribe`d listener) asserted
//!      EXACTLY, element-wise, against the precise expected outer change stream
//!      (count + per-event `{start,len}` / `{from,to,len}`).
//!   2. **Reference-model equivalence** — `full_sweep(proxy) == ref_sorted(post,
//!      cmp)`, the naive stable sort recomputed from scratch.
//!   3. **Replay-oracle equivalence** — `replay(initial_view, &ValueCapture) ==
//!      ref_sorted(post, cmp)`, the pure model-free reducer over the emitted
//!      stream — and the two oracles are asserted to agree.

use crate::common;
#[allow(unused_imports)]
use openapp_model::ModelChannels;

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, Notifier, SortedListModel, Subscription};

use common::{full_sweep, ref_sorted, replay, CapturedChange, ValueCapture};

// ===========================================================================
// FIXTURE — a hand-written ListModel that can emit genuine MULTI-ROW changes.
// ===========================================================================

/// A `Vec<u32>` backing + the real p5m-01 substrate. Each `*_run` mutator
/// mutates the backing in place, THEN emits ONE multi-row `ListChange` through
/// the genuine `Notifier::notify` body — the production-shaped emit the
/// `SortedListModel` handlers consume.
struct RunList {
    rows: RefCell<Vec<u32>>,
    notifier: Notifier<ListChange>,
}

impl RunList {
    fn from(items: Vec<u32>) -> Self {
        RunList {
            rows: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }
    }

    /// Insert `values.len()` consecutive rows starting at inner index `start`;
    /// emit a SINGLE `Inserted { start, len: values.len() }` (the multi-row insert
    /// `VecModel` never produces).
    fn insert_run(&self, start: usize, values: &[u32]) {
        {
            let mut rows = self.rows.borrow_mut();
            for (k, v) in values.iter().enumerate() {
                rows.insert(start + k, *v);
            }
        }
        self.notifier.notify(&ListChange::Inserted {
            start,
            len: values.len(),
        });
    }

    /// Remove `len` consecutive rows starting at inner index `start`; emit a
    /// SINGLE `Removed { start, len }` (the multi-row contiguous-inner removal
    /// `VecModel` never produces except via a full `clear`).
    fn remove_run(&self, start: usize, len: usize) {
        {
            let mut rows = self.rows.borrow_mut();
            rows.drain(start..start + len);
        }
        self.notifier.notify(&ListChange::Removed { start, len });
    }

    /// Overwrite `values.len()` consecutive rows starting at inner index `start`
    /// in place; emit a SINGLE `Updated { start, len: values.len() }`.
    fn update_run(&self, start: usize, values: &[u32]) {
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

impl ListModel for RunList {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.rows.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.rows.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for RunList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

/// A thin shared handle over `Rc<RunList>`: cloning yields another handle to the
/// SAME backing + substrate, so a mutation through the driver handle reaches the
/// listener the proxy registered through its own handle.
#[derive(Clone)]
struct Shared(Rc<RunList>);

impl Shared {
    fn from(items: Vec<u32>) -> Self {
        Shared(Rc::new(RunList::from(items)))
    }
    fn insert_run(&self, start: usize, values: &[u32]) {
        self.0.insert_run(start, values);
    }
    fn remove_run(&self, start: usize, len: usize) {
        self.0.remove_run(start, len);
    }
    fn update_run(&self, start: usize, values: &[u32]) {
        self.0.update_run(start, values);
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

fn asc(a: &u32, b: &u32) -> Ordering {
    a.cmp(b)
}

/// Subscribe a plain capture buffer to the proxy; returns `(buffer, Subscription)`.
fn capture(s: &SortedListModel<Shared>) -> (Rc<RefCell<Vec<ListChange>>>, Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = s.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

/// Build a value-capture on an `Rc<SortedListModel<Shared>>` for the replay
/// oracle; returns `(seed_view, ValueCapture)`. The seed is the proxy's full
/// sweep captured BEFORE the capture window opened.
fn value_capture(proxy: &Rc<SortedListModel<Shared>>) -> (Vec<u32>, ValueCapture<u32>) {
    let seed = full_sweep(&**proxy);
    let weak = Rc::downgrade(proxy);
    let cap = ValueCapture::new(&**proxy, move || match weak.upgrade() {
        Some(p) => full_sweep(&*p),
        None => Vec::new(),
    });
    (seed, cap)
}

// ===========================================================================
// GAP #1 — on_inner_inserted MULTI-ROW (`len >= 2`), lines 279-316.
// ===========================================================================
//
// Kills:
//   * `*inner_idx += len` -> `+= 1` (the survivor shift under-counts the run).
//   * loop bound `0..len` -> `0..1` (only the first new row inserted).
//   * `start + offset` -> `start` (all rows resolve to one inner index).
//   * deletion of the shift loop.

/// A genuine multi-row inner `Inserted { start, len: 3 }` lands each of the three
/// new rows at its OWN true sorted slot, emits EXACTLY three `Inserted{_,1}`
/// events at those slots, and leaves the view fully sorted.
#[test]
fn multi_row_inserted_len3_places_each_row_at_its_sorted_slot() {
    // Inner [50,10,40,20,30] sorts to [10,20,30,40,50]. The indirection is a
    // non-identity permutation, so a survivor-shift mutant (`+= 1` instead of
    // `+= len`) corrupts the stored inner-indices and the sweep diverges.
    let driver = Shared::from(vec![50, 10, 40, 20, 30]);
    let proxy: Rc<SortedListModel<Shared>> = Rc::new(SortedListModel::new(driver.clone(), asc));
    assert_eq!(
        full_sweep(&*proxy),
        vec![10, 20, 30, 40, 50],
        "initial sorted view"
    );

    let (buf, _sub) = capture(&proxy);
    let (seed, cap) = value_capture(&proxy);

    // Insert a contiguous run of THREE new inner rows at inner index 1:
    // values [5, 25, 99]. Post-inner: [50, 5, 25, 99, 10, 40, 20, 30].
    // 5  -> front  (outer 0)
    // 25 -> between 20 and 30 (outer position computed at emit time, after 5 in)
    // 99 -> back
    driver.insert_run(1, &[5, 25, 99]);

    // Post-inner contents and the reference sorted view.
    let post_inner = vec![50u32, 5, 25, 99, 10, 40, 20, 30];
    let reference = ref_sorted(&post_inner, asc); // [5,10,20,25,30,40,50,99]
    assert_eq!(
        reference,
        vec![5, 10, 20, 25, 30, 40, 50, 99],
        "sanity: reference stable sort of the post-insert inner"
    );

    // ORACLE 1 — the captured outer stream is EXACTLY three Inserted{_,1} events.
    // Their `start` values are the outer positions each new row took AT EMIT TIME
    // (sequentially, against the growing view):
    //   * 5  inserted into [10,20,30,40,50] -> outer 0
    //   * 25 inserted into [5,10,20,30,40,50] -> outer 3 (between 20 and 30)
    //   * 99 inserted into [5,10,20,25,30,40,50] -> outer 7 (the back)
    let emitted = buf.borrow().clone();
    assert_eq!(
        emitted,
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 3, len: 1 },
            ListChange::Inserted { start: 7, len: 1 },
        ],
        "a 3-row inner Inserted emits EXACTLY three single-row Inserted events at \
         each new row's true sorted slot (loop-bound / shift mutants drop or \
         mis-place events)"
    );

    // ORACLE 2 — the rendered view equals the reference.
    let rendered = full_sweep(&*proxy);
    assert_eq!(
        rendered, reference,
        "ORACLE 2: the view is fully sorted with all three new rows placed correctly"
    );

    // ORACLE 3 — the emitted stream replays to the same reference, and the two
    // oracles agree.
    let captured: Vec<CapturedChange<u32>> = cap.captured();
    let replayed = replay(seed.clone(), &captured);
    assert_eq!(
        replayed, reference,
        "ORACLE 3: replaying the captured outer stream reconstructs the sorted view"
    );
    assert_eq!(rendered, replayed, "the two oracles agree");
}

/// A multi-row insert whose new rows all sort to the BACK, distinct from the
/// shift count — pins `*inner_idx += len` (not `+= 1`) directly: every pre-
/// existing inner index must shift up by exactly `len == 4`, else the survivors
/// re-query the wrong values.
#[test]
fn multi_row_inserted_survivor_shift_is_by_len_not_one() {
    // Inner [3, 1, 2] sorts to [1, 2, 3] (indirection [1,2,0]). Insert FOUR rows
    // at the FRONT (inner index 0): [10,11,12,13]. Every pre-existing inner index
    // (0,1,2) must shift up by 4 so the survivors still point at 3,1,2.
    let driver = Shared::from(vec![3, 1, 2]);
    let proxy: Rc<SortedListModel<Shared>> = Rc::new(SortedListModel::new(driver.clone(), asc));
    assert_eq!(full_sweep(&*proxy), vec![1, 2, 3]);

    let (buf, _sub) = capture(&proxy);
    let (seed, cap) = value_capture(&proxy);

    driver.insert_run(0, &[10, 11, 12, 13]);

    // Post-inner: [10,11,12,13,3,1,2] -> sorts to [1,2,3,10,11,12,13].
    let post_inner = vec![10u32, 11, 12, 13, 3, 1, 2];
    let reference = ref_sorted(&post_inner, asc);
    assert_eq!(reference, vec![1, 2, 3, 10, 11, 12, 13]);

    // The four inserted rows all sort to the BACK (outer 3,4,5,6), inserted
    // sequentially against the growing view.
    let emitted = buf.borrow().clone();
    assert_eq!(
        emitted,
        vec![
            ListChange::Inserted { start: 3, len: 1 },
            ListChange::Inserted { start: 4, len: 1 },
            ListChange::Inserted { start: 5, len: 1 },
            ListChange::Inserted { start: 6, len: 1 },
        ],
        "four new back-sorting rows emit four Inserted events at the growing tail"
    );

    let rendered = full_sweep(&*proxy);
    assert_eq!(
        rendered, reference,
        "survivors (3,1,2) re-query correctly only if shifted by len==4, not by 1"
    );
    let replayed = replay(seed, &cap.captured());
    assert_eq!(replayed, reference);
    assert_eq!(rendered, replayed);
}

// ===========================================================================
// GAP #2 — on_inner_removed MULTI-ROW with SCATTERED outer positions, :329-367.
// ===========================================================================
//
// Kills:
//   * `*inner_idx -= len` -> `-= 1` (survivor down-shift under-counts).
//   * `.rev()` removed from the remove loop (lowest-first invalidates indices).
//   * the `inner_idx >= start && inner_idx < end` window-filter boundary.

/// A multi-row inner `Removed { start: 1, len: 2 }` whose removed inner rows map
/// to NON-CONTIGUOUS, interleaved outer positions: the survivors must down-shift
/// correctly and the proxy must emit one `Reset` whose snapshot replays to the
/// surviving sorted view.
#[test]
fn multi_row_removed_scattered_outer_positions_keeps_view_sorted() {
    // Inner [50,10,40,20,30] sorts to [10,20,30,40,50].
    // Indirection (outer -> inner): [1,3,4,2,0]  (value@outer: 10,20,30,40,50).
    // Remove inner indices {1,2} == values {10, 40}. Those sit at SCATTERED outer
    // positions 0 (value 10) and 3 (value 40) — not adjacent in sorted space.
    let driver = Shared::from(vec![50, 10, 40, 20, 30]);
    let proxy: Rc<SortedListModel<Shared>> = Rc::new(SortedListModel::new(driver.clone(), asc));
    assert_eq!(full_sweep(&*proxy), vec![10, 20, 30, 40, 50]);

    let (buf, _sub) = capture(&proxy);
    let (seed, cap) = value_capture(&proxy);

    // Remove the contiguous INNER run [1, 3) == inner indices 1,2 (values 10, 40).
    driver.remove_run(1, 2);

    // Post-inner: [50, 20, 30] -> sorts to [20, 30, 50].
    let reference = ref_sorted(&[50u32, 20, 30], asc);
    assert_eq!(reference, vec![20, 30, 50]);

    // Scattered removals cannot be represented by one range. A single Reset
    // describes the already-committed live view to both old and new subscribers.
    let emitted = buf.borrow().clone();
    assert_eq!(emitted, vec![ListChange::Reset]);

    // ORACLE 2 — the surviving rows (50,20,30) are correctly down-shifted and
    // re-sorted.
    let rendered = full_sweep(&*proxy);
    assert_eq!(
        rendered, reference,
        "ORACLE 2: survivors down-shifted by len==2 and the view stays sorted"
    );

    // ORACLE 3 — the reset snapshot replays to the surviving view.
    let replayed = replay(seed, &cap.captured());
    assert_eq!(
        replayed, reference,
        "ORACLE 3: the Reset snapshot replays to the surviving sorted view"
    );
    assert_eq!(rendered, replayed);
    let _ = cap;
}

/// A contiguous-removal shape with many survivors above the removed window, pinning
/// the `*inner_idx -= len` survivor down-shift across a wide gap (a `-= 1` mutant
/// leaves the high survivors pointing at wrong inner rows).
#[test]
fn multi_row_removed_survivor_downshift_is_by_len_not_one() {
    // Inner [0,1,2,3,4,5,6,7] is already sorted (identity indirection). Remove the
    // contiguous inner run [2, 5) == inner indices 2,3,4 (values 2,3,4). The
    // removed rows sit at outer positions 2,3,4 (contiguous here), but the FIVE
    // survivors include indices 5,6,7 which must down-shift by 3 (== len) to
    // 2,3,4. A `-= 1` mutant would leave them at 4,5,6 -> re-query wrong values.
    let driver = Shared::from(vec![0, 1, 2, 3, 4, 5, 6, 7]);
    let proxy: Rc<SortedListModel<Shared>> = Rc::new(SortedListModel::new(driver.clone(), asc));
    assert_eq!(full_sweep(&*proxy), vec![0, 1, 2, 3, 4, 5, 6, 7]);

    let (buf, _sub) = capture(&proxy);
    let (seed, cap) = value_capture(&proxy);

    driver.remove_run(2, 3); // remove values 2,3,4

    let reference = ref_sorted(&[0u32, 1, 5, 6, 7], asc);
    assert_eq!(reference, vec![0, 1, 5, 6, 7]);

    // Contiguous outer removals preserve precision in one committed range.
    let emitted = buf.borrow().clone();
    assert_eq!(emitted, vec![ListChange::Removed { start: 2, len: 3 }]);

    let rendered = full_sweep(&*proxy);
    assert_eq!(
        rendered, reference,
        "high survivors (5,6,7) re-query correctly only if down-shifted by len==3"
    );
    let replayed = replay(seed, &cap.captured());
    assert_eq!(replayed, reference);
    assert_eq!(rendered, replayed);
}

// ===========================================================================
// GAP #5 — on_inner_updated MULTI-ROW (`len >= 2`), lines 405-460.
// ===========================================================================
//
// The single-row update path is covered by sorted_updated_emits_moved.rs and the
// batch oracles by sorted_multi_row_updated_batch.rs (which assert the oracles
// but NOT the exact per-event emit stream for an interior batch). Here we pin the
// EXACT emitted event sequence (count + each Moved/Updated payload) for a small
// len==2 batch where earlier relocations shift the coordinate space later ones
// see — the precise behaviour the loop-bound and `end = start+len` mutants break.

/// A two-row `Updated { start, len: 2 }` where BOTH rows change sort position:
/// the proxy emits EXACTLY two events (each Moved/Updated as appropriate, in
/// inner-index iteration order), and the post-batch view is fully sorted.
#[test]
fn multi_row_updated_len2_emits_two_events_and_stays_sorted() {
    // Inner [10, 20, 30, 40] sorted identity [10,20,30,40].
    // Update inner indices {0,1} (start=0,len=2): 10->35, 20->5.
    //   * inner 0 (was outer 0, value 10) becomes 35 -> moves toward the back.
    //   * inner 1 (was outer 1, value 20) becomes 5 -> moves to the front.
    // Post-inner [35, 5, 30, 40] -> sorts to [5, 30, 35, 40].
    let driver = Shared::from(vec![10, 20, 30, 40]);
    let proxy: Rc<SortedListModel<Shared>> = Rc::new(SortedListModel::new(driver.clone(), asc));
    assert_eq!(full_sweep(&*proxy), vec![10, 20, 30, 40]);

    let (buf, _sub) = capture(&proxy);
    let (seed, cap) = value_capture(&proxy);

    driver.update_run(0, &[35, 5]);

    let reference = ref_sorted(&[35u32, 5, 30, 40], asc);
    assert_eq!(reference, vec![5, 30, 35, 40]);

    // The proxy processes inner index 0 first, then inner index 1, in inner-index
    // order. Per the owner-revised DD-40c contract each row announces its in-place
    // content change with an `Updated` at its pre-move position FIRST, then a
    // `Moved` IF it is no longer legally positioned:
    //   * inner 0 (10 -> 35): Updated{0} then Moved{0 -> 2} (relocates back).
    //   * inner 1 (5, now at outer 0 after inner 0 relocated): Updated{0}; it is
    //     legally the smallest, so NO Moved.
    // A loop-bound mutant (`start..start+1`) or `end = start + 1` mutant drops the
    // second row's events and leaves it mis-sorted (caught here AND by the
    // reference/replay oracles). The EXACT stream is pinned element-wise; the
    // replay oracle independently reconstructs the sorted view from it.
    let emitted = buf.borrow().clone();
    assert_eq!(
        emitted,
        vec![
            ListChange::Updated { start: 0, len: 1 },
            ListChange::Moved {
                from: 0,
                to: 2,
                len: 1
            },
            ListChange::Updated { start: 0, len: 1 },
        ],
        "the two-row batch emits the exact Updated/Moved stream in inner-index \
         order; got {emitted:?}"
    );

    let rendered = full_sweep(&*proxy);
    assert_eq!(
        rendered, reference,
        "ORACLE 2: the two-row batch leaves the view fully sorted — a loop that \
         relocates only the first row leaves [35,_,_,_] mis-placed"
    );
    let replayed = replay(seed, &cap.captured());
    assert_eq!(
        replayed, reference,
        "ORACLE 3: the emitted two-event stream replays to the sorted view \
         (intermediate coordinate space across the batch is internally consistent)"
    );
    assert_eq!(rendered, replayed, "the two oracles agree");
}

/// A two-row `Updated { start, len: 2 }` where one batch row's value is UNCHANGED
/// (so it stays at its outer position → a bare per-row `Updated`, no `Moved`) and
/// the other row moves (→ per-row `Updated` then `Moved`). Pins that the
/// legality (move-or-not) decision is taken INDEPENDENTLY per iteration of the
/// multi-row loop, inside the batch.
#[test]
fn multi_row_updated_unchanged_row_in_batch_emits_updated() {
    // Inner [10, 20, 30, 40] identity. Update {0,1} (start=0,len=2): 10->10
    // (UNCHANGED value, but still part of the emitted batch), 20->5.
    //   * inner 0 (10 -> 10): value unchanged; still legally positioned -> a bare
    //     per-row Updated{0}, no Moved.
    //   * inner 1 (20 -> 5): becomes the smallest -> per-row Updated{1} then
    //     Moved{1 -> 0}.
    // Post-inner [10, 5, 30, 40] -> sorts to [5, 10, 30, 40].
    let driver = Shared::from(vec![10, 20, 30, 40]);
    let proxy: Rc<SortedListModel<Shared>> = Rc::new(SortedListModel::new(driver.clone(), asc));

    let (buf, _sub) = capture(&proxy);
    let (seed, cap) = value_capture(&proxy);

    driver.update_run(0, &[10, 5]);

    let reference = ref_sorted(&[10u32, 5, 30, 40], asc);
    assert_eq!(reference, vec![5, 10, 30, 40]);

    let emitted = buf.borrow().clone();
    // The unchanged row emits a BARE Updated (legally positioned -> no Moved); the
    // moved row emits Updated-then-Moved. The per-row legality decision is taken
    // independently, so the exact interleaved stream proves it is not decided once
    // for the whole batch.
    assert_eq!(
        emitted,
        vec![
            ListChange::Updated { start: 0, len: 1 },
            ListChange::Updated { start: 1, len: 1 },
            ListChange::Moved {
                from: 1,
                to: 0,
                len: 1
            },
        ],
        "the unchanged row emits a bare Updated (no relocation) and the moved row \
         emits Updated-then-Moved, interleaved in inner-index order; got {emitted:?}"
    );

    let rendered = full_sweep(&*proxy);
    assert_eq!(rendered, reference);
    let replayed = replay(seed, &cap.captured());
    assert_eq!(replayed, reference);
    assert_eq!(rendered, replayed);
}
