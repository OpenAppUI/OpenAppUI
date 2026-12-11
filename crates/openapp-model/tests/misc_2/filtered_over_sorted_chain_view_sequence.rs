//! W-43.1 WITNESS — the `docs/MODEL_VIEW.md:303-305` left-to-right pipeline
//! `FilteredListModel<SortedListModel<VecModel<i32>>>` composes **type-for-type**
//! and translates a mix of inner inserts/removes **correctly through BOTH proxy
//! layers**.
//!
//! Card: p5m-43 (docs/build/phase5.0-Model/p5m-43-proxy-composition-and-subscription.md §4 / DD-1 / DD-2).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5 (W-43.1).
//!
//! # The composed pipeline (DD-1 — the documented nesting, NOT the reverse)
//!
//! `MODEL_VIEW.md:303-305` sorts **then** filters: the comparator runs over the
//! full inner set; the predicate runs over the sorted order. This witness pins
//! exactly that nesting —
//!
//! ```text
//!   FilteredListModel< SortedListModel< VecModel<i32> > >
//!       (keeps evens)        (ascending)       (the data)
//! ```
//!
//! Sorted (ascending) reorders all inner rows; Filtered (keep `x % 2 == 0`)
//! drops the odds from the *sorted* order. The outermost `filtered` value is
//! itself a `ListModel<Item = i32>`, so the view side reads `len()`/`item()` /
//! `subscribe()` over the **sorted-then-filtered** projection
//! (`MODEL_VIEW.md:305` `ListView::new(filtered)`). This card composes the
//! p5m-40/p5m-41 proxies — it edits neither.
//!
//! # Two coupled band-aid-immune observables (AP#15)
//!
//! 1. **Composed rendered sequence (behavioral capture — a real `item()` sweep,
//!    never a bool/return-proxy).** After each settling point, the FULL
//!    `(0..filtered.len()).map(|i| filtered.item(i).unwrap()).collect()` is
//!    asserted to equal the **independently-computed** sorted-then-filtered
//!    ground truth (sort the live inner multiset, drop the odds). A proxy that
//!    mistranslates `{start,len}` across the two layers renders a sequence that
//!    does not equal sorted-then-filtered → RED.
//!
//! 2. **Correctly-translated change buffer through BOTH layers (the core).** A
//!    listener `subscribe`d on the OUTERMOST proxy (`filtered`) captures, for
//!    every `&ListChange`, the change **together with a snapshot of the live
//!    outer view taken synchronously inside the callback** (changes fire
//!    synchronously *inside the mutation*, `MODEL_VIEW.md:282`, so at callback
//!    time the proxy already holds its post-change state — the inserted/updated
//!    values are readable at their final coordinates *for this event*). The
//!    `(change, snapshot)` stream is the separate event-stream observable that
//!    pins translation correctness independently of the final `item()` sweep. It
//!    is checked three ways, each immune to a different band-aid:
//!
//!    a. **Replay-equals-render (the strongest check).** Each captured event is
//!    applied, in order, to a fresh reference `Vec<i32>` by a reducer over
//!    `Inserted`/`Removed`/`Updated`/`Reset` in the **filtered coordinate
//!    space**, drawing the inserted/updated *values* from that event's own
//!    at-fire snapshot (so a position reused across two inserts does not alias
//!    a stale value — the bug a "read the FINAL view" replay would hit). After
//!    the whole event stream replays, the reconstructed vector MUST equal the
//!    live `item()` sweep. A wrong `{start,len}` on ANY event makes the replay
//!    diverge from the real render → RED. A *swallowed* event leaves the
//!    replay short → RED. A *phantom* event at a wrong offset corrupts the
//!    replay → RED. (A documented `Reset` downgrade, `MODEL_VIEW.md:310`, is
//!    honored: the reducer re-syncs to that event's snapshot, so a proxy that
//!    legitimately downgrades still greens — the check pins *coordinate
//!    correctness*, not a specific variant choice.)
//!
//!    b. **No phantom event for a filtered-out (odd) inner insert.** Inserting an
//!    **odd** value changes the sorted layer but the filter drops it; the
//!    outer buffer must record **no `Inserted`** (and the rendered sequence is
//!    unchanged). A `FilteredListModel` that forwards a sorted-layer event
//!    without re-mapping (fires a phantom `Inserted` for a dropped row) → RED.
//!
//!    c. **Even-value inserts DO propagate (not swallowed by either layer).** An
//!    **even** inner insert lands at its sorted-then-filtered position and the
//!    outer buffer records a real `Inserted`/`Reset` that grows the view. A
//!    layer that swallows the change entirely leaves the buffer empty/short
//!    and the replay short → RED.
//!
//! # Wrong-fixes this catches (card §4 / DD-2 is_red matrix)
//!
//!   - `SortedListModel` emitting the inner `{start,len}` **verbatim** (forgets
//!     the sort-position translation): the sorted-layer offsets disagree with the
//!     real sorted order, so the filtered re-map lands events at wrong filtered
//!     offsets → replay diverges from render → RED.
//!   - `FilteredListModel` forwarding a sorted-layer event **without** re-mapping
//!     into filtered coordinates, or firing a phantom event for a filtered-out
//!     insert → wrong `{start,len}` / extra event → replay corrupts / phantom
//!     check fails → RED.
//!   - Either layer **failing to propagate** (swallowing the inner change): the
//!     buffer is empty/short, the replay is short → RED.
//!   - Both layers translating correctly (binary-search sort position → filtered
//!     re-map / documented `Reset` downgrade): rendered sequence == sorted-then-
//!     filtered AND the buffer's events reconstruct the live view in final
//!     coordinates → GREEN.
//!
//! is_red = true (conceptual) — GREEN against the correct composed translation,
//! RED under every named mistranslation / failed-propagation above.
//!
//! # How the witness fires a REAL inner mutation through the composed pipeline
//!
//! Each proxy owns its inner model privately (DD-40a/DD-41a: the proxy is the
//! sole indirection authority — it exposes no inner-mutation method). To drive a
//! genuine inner `Inserted`/`Removed` from this integration test, the inner
//! `VecModel<i32>` is held behind a **shared handle** — a thin `SharedVec`
//! newtype wrapping `Rc<VecModel<i32>>` that implements `ListModel` by delegating
//! every method to the inner `VecModel`. The witness keeps one `SharedVec` and
//! hands the Sorted proxy a `clone()` of it (same underlying `VecModel`, same
//! listener registry). This is exactly the `SortedListModel::new(model.clone(),
//! …)` shape `MODEL_VIEW.md:303` documents, and the same shared-handle seam the
//! W-40.1 witness uses — a legitimate custom `ListModel` backing
//! (`MODEL_VIEW.md:36`), with no test-only hook on either proxy. The outermost
//! `filtered` proxy is held behind an `Rc` so the capture listener can read the
//! live view (via a `Weak` upgrade) from inside its callback.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::{Rc, Weak};

use openapp_model::{
    FilteredListModel, ListChange, ListModel, SortedListModel, Subscription, VecModel,
};

/// A thin shared handle over a `VecModel<i32>`: `Rc<VecModel<i32>>` with a
/// `ListModel` impl that delegates to the inner model. Cloning yields another
/// handle to the **same** `VecModel` (same data, same listener registry), so a
/// mutation through one handle is observed by a listener registered through
/// another (the Sorted proxy's). This is the `model.clone()` shared-handle of
/// `MODEL_VIEW.md:303`.
#[derive(Clone)]
struct SharedVec(Rc<VecModel<i32>>);

impl SharedVec {
    fn from(items: Vec<i32>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
    }
    /// Append a row, firing the real `ListChange::Inserted { start: old_len,
    /// len: 1 }` into every registered listener (the Sorted proxy's included).
    fn push(&self, value: i32) {
        self.0.push(value);
    }
    /// Remove the row at `index`, firing the real `ListChange::Removed`.
    fn remove(&self, index: usize) -> i32 {
        self.0.remove(index)
    }
    /// The current backing rows, as a plain `Vec<i32>` — used to compute the
    /// independent sorted-then-filtered ground truth.
    fn snapshot(&self) -> Vec<i32> {
        (0..self.0.len()).map(|i| self.0.item(i).unwrap()).collect()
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

/// The pipeline under test: `FilteredListModel<SortedListModel<SharedVec>>`
/// (keep evens over an ascending sort). The closure types are spelled out so the
/// nesting is pinned at the type level.
type SortedAsc = SortedListModel<SharedVec>;
type FilteredEvens = FilteredListModel<SortedAsc, fn(&i32) -> bool>;

/// One captured outer event: the `ListChange` together with a snapshot of the
/// live outer view taken **at fire time** (synchronously inside the callback).
/// The snapshot lets the replay reducer recover the inserted/updated *values* at
/// that event's coordinates without aliasing a position later reused.
#[derive(Clone)]
struct CapturedEvent {
    change: ListChange,
    /// `filtered.item(0..len)` read inside the callback, after the change applied.
    snapshot: Vec<i32>,
}

/// The independent ground truth: sort the live inner multiset ascending, then
/// drop the odds. This is computed in the test, NOT read from the proxy, so it
/// cannot be satisfied by a proxy that simply echoes its own (possibly wrong)
/// state.
fn sorted_then_filtered(inner: &[i32]) -> Vec<i32> {
    let mut v: Vec<i32> = inner.to_vec();
    v.sort_unstable();
    v.retain(|x| x % 2 == 0);
    v
}

/// Read the OUTERMOST proxy's full rendered window through the real read surface.
fn render(filtered: &FilteredEvens) -> Vec<i32> {
    (0..filtered.len())
        .map(|i| filtered.item(i).unwrap())
        .collect()
}

/// Replay the captured outer change stream onto a fresh `Vec<i32>` **in the
/// filtered coordinate space**, drawing inserted/updated values from each event's
/// own at-fire snapshot. The reconstructed vector must equal the live `item()`
/// sweep — that equality is the band-aid-immune proof that every captured
/// event's `{start,len}` is correct in the filtered view's coordinates.
///
/// - `Inserted { start, len }` — splice in `snapshot[start..start+len]`.
/// - `Removed { start, len }` — drain `[start, start+len)`.
/// - `Updated { start, len }` — overwrite `[start, start+len)` from `snapshot`.
/// - `Reset` — re-sync the reference model to this event's snapshot (the
///   documented downgrade, `MODEL_VIEW.md:310`).
fn replay(events: &[CapturedEvent]) -> Vec<i32> {
    let mut model: Vec<i32> = Vec::new();
    for ev in events {
        match ev.change {
            ListChange::Inserted { start, len } => {
                let inserted: Vec<i32> = ev.snapshot[start..start + len].to_vec();
                model.splice(start..start, inserted);
            }
            ListChange::Removed { start, len } => {
                model.drain(start..start + len);
            }
            ListChange::Updated { start, len } => {
                model[start..start + len].clone_from_slice(&ev.snapshot[start..start + len]);
            }
            ListChange::Reset => {
                // Documented downgrade: the view was rebuilt from scratch —
                // re-sync to the snapshot captured at the Reset's fire time.
                model = ev.snapshot.clone();
            }
            // `ListChange` is `#[non_exhaustive]`; a `Moved` cannot originate at
            // the FILTERED layer in this pipeline (Filtered downgrades a Moved to
            // Reset). Handle it defensively against the at-fire snapshot.
            ListChange::Moved { .. } => {
                model = ev.snapshot.clone();
            }
        }
    }
    model
}

#[test]
fn filtered_over_sorted_composes_and_translates_through_both_layers() {
    // ---- Build the documented pipeline, type-for-type (DD-1) ----------------
    // Start from an EMPTY inner model so the change buffer captures the entire
    // construction of the view from change events (nothing is pre-seeded into
    // the proxies' indirection before we subscribe).
    let inner = SharedVec::from(vec![]);
    let driver = inner.clone(); // the witness's handle to the SAME VecModel

    let ascending: fn(&i32, &i32) -> Ordering = |a, b| a.cmp(b);
    let sorted: SortedAsc = SortedListModel::new(inner, ascending);

    let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
    // The outermost proxy behind an `Rc` so the capture listener can read the
    // live view from inside its callback (via a `Weak` upgrade, cycle-free).
    let filtered: Rc<FilteredEvens> = Rc::new(FilteredListModel::new(sorted, keeps_evens));

    // Sanity: the empty pipeline renders empty.
    assert_eq!(render(&filtered), Vec::<i32>::new());
    assert_eq!(filtered.len(), 0);

    // ---- Subscribe the captured-change buffer on the OUTERMOST proxy --------
    // The `FnMut` listener owns its `Rc<RefCell<Vec<CapturedEvent>>>` (DD1) and a
    // `Weak<FilteredEvens>` it upgrades to snapshot the live view at fire time.
    let buf: Rc<RefCell<Vec<CapturedEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let weak_filtered: Weak<FilteredEvens> = Rc::downgrade(&filtered);
    let _sub: Subscription = filtered.subscribe(move |c: &ListChange| {
        // Snapshot the live outer view synchronously inside the callback — the
        // change has already applied (synchronous fire inside the mutation).
        let snapshot = match weak_filtered.upgrade() {
            Some(f) => render(&f),
            None => Vec::new(),
        };
        buf_in.borrow_mut().push(CapturedEvent {
            change: c.clone(),
            snapshot,
        });
    });

    // A running model of the live inner multiset, to compute the ground truth.
    let mut live_inner: Vec<i32> = Vec::new();

    // A small helper: after a settling point, assert (1) the rendered sequence
    // equals the independent sorted-then-filtered ground truth, and (2) the
    // replay of the WHOLE captured buffer reconstructs the live render.
    macro_rules! assert_settled {
        () => {{
            let expected = sorted_then_filtered(&live_inner);
            let rendered = render(&filtered);
            assert_eq!(
                rendered, expected,
                "rendered sequence must equal sorted-then-filtered of the live inner set\n  \
                 live_inner = {:?}\n  rendered = {:?}\n  expected = {:?}",
                live_inner, rendered, expected
            );
            // The buffer must reconstruct the live render in filtered
            // coordinates — a wrong {start,len} on any event diverges here.
            let replayed = replay(&buf.borrow());
            assert_eq!(
                replayed, rendered,
                "replaying the captured outer change buffer must reconstruct the live \
                 rendered view (every event's {{start,len}} is correct in filtered coordinates)\n  \
                 replayed = {:?}\n  rendered = {:?}",
                replayed, rendered
            );
            // Also cross-check the driver snapshot matches our running model.
            assert_eq!(
                driver.snapshot(),
                live_inner,
                "the witness's running inner model must match the live VecModel"
            );
        }};
    }

    // ---- (1) Push a scrambled mix; assert at each settling point ------------
    // Sequence chosen so the sorted-then-filtered view is non-trivial and so
    // odd-value inserts (5, 3, 1, 7) exercise the FILTERED-OUT no-phantom path
    // while even inserts (2, 8, 6, 4) exercise the propagate-and-translate path.
    for &v in &[5, 2, 8, 3, 6, 1, 7, 4] {
        let buf_len_before = buf.borrow().len();
        driver.push(v);
        live_inner.push(v);

        let is_even = v % 2 == 0;
        let buf_len_after = buf.borrow().len();
        if is_even {
            // An even value MUST propagate to a real outer event (Inserted, or a
            // documented Reset). The buffer grew.
            assert!(
                buf_len_after > buf_len_before,
                "an even inner insert ({v}) must propagate an outer change through both layers \
                 (buffer must grow); before={buf_len_before} after={buf_len_after}"
            );
        } else {
            // An odd value is dropped by the filter: the sorted layer changed but
            // the outer buffer must record NO new event (no phantom). This is the
            // band-aid-immune "no phantom event for a filtered-out insert" check.
            assert_eq!(
                buf_len_after, buf_len_before,
                "an odd inner insert ({v}) is filtered out — the outer buffer must record NO \
                 phantom event; before={buf_len_before} after={buf_len_after}"
            );
        }
        assert_settled!();
    }

    // After all eight pushes: live_inner = [5,2,8,3,6,1,7,4]; sorted-then-
    // filtered = [2,4,6,8]. Pin it explicitly so the ground-truth helper itself
    // cannot drift unnoticed.
    assert_eq!(
        render(&filtered),
        vec![2, 4, 6, 8],
        "the composed view is exactly the evens in ascending order"
    );

    // ---- (2) Remove a mix of kept (even) and dropped (odd) inner rows -------
    // Remove inner index 0 (value 5, odd → dropped by filter): no phantom outer
    // removal of a kept row; the view is unchanged contents-wise.
    {
        let removed = driver.remove(0); // value 5
        assert_eq!(removed, 5);
        live_inner.remove(0);
        let rendered = render(&filtered);
        assert_eq!(
            rendered,
            vec![2, 4, 6, 8],
            "removing a filtered-out (odd) inner row leaves the kept view unchanged"
        );
        assert_settled!();
    }

    // Remove a KEPT (even) inner row. live_inner is now [2,8,3,6,1,7,4]. Remove
    // the inner row holding value 8 — a kept row → the outer view must drop 8.
    {
        let pos8 = live_inner.iter().position(|&x| x == 8).unwrap();
        let removed = driver.remove(pos8);
        assert_eq!(removed, 8);
        live_inner.remove(pos8);
        let rendered = render(&filtered);
        assert_eq!(
            rendered,
            vec![2, 4, 6],
            "removing a kept (even) inner row drops it from the composed view"
        );
        assert_settled!();
    }

    // ---- (3) Final whole-stream replay sanity -------------------------------
    // The buffer now holds the entire life of the view. Replaying it from empty
    // must reconstruct the final rendered window exactly — the end-to-end proof
    // that every translated event, through BOTH layers, carried correct filtered
    // coordinates.
    let final_render = render(&filtered);
    let final_replay = replay(&buf.borrow());
    assert_eq!(
        final_replay, final_render,
        "the ENTIRE captured outer change stream replays to the final rendered view"
    );
    assert_eq!(
        final_render,
        vec![2, 4, 6],
        "final composed view after the mix of inserts and removes"
    );

    // The buffer is non-trivially populated (the pipeline actually propagated
    // events — not a silent swallow that trivially 'replays' to an empty view).
    assert!(
        buf.borrow().len() >= 4,
        "the pipeline propagated multiple translated events through both layers; \
         buffer len = {}",
        buf.borrow().len()
    );
}

/// A focused companion check: an inner insert of an EVEN value lands at the
/// correct sorted-then-filtered position, and the single captured outer event's
/// `{start,len}` matches that position — pinning the *coordinate* of one event
/// (not just the aggregate replay), so a layer that emits the right COUNT of
/// events at the wrong OFFSET is still caught.
#[test]
fn even_insert_lands_at_its_sorted_then_filtered_outer_position() {
    // Seed sorted-then-filtered view = [2, 6, 8] (inner [8,2,6], odds none).
    let inner = SharedVec::from(vec![8, 2, 6]);
    let driver = inner.clone();
    let ascending: fn(&i32, &i32) -> Ordering = |a, b| a.cmp(b);
    let sorted: SortedAsc = SortedListModel::new(inner, ascending);
    let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
    let filtered: FilteredEvens = FilteredListModel::new(sorted, keeps_evens);

    assert_eq!(render(&filtered), vec![2, 6, 8], "seed view");

    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub: Subscription = filtered.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });

    // Insert an even value (4) — pushed at inner tail. In the sorted order it
    // belongs between 2 and 6, and after the filter (all of [2,4,6,8] are even)
    // it occupies OUTER (filtered) position 1.
    driver.push(4);

    // Exactly one outer event, an Inserted at filtered position 1 (NOT a Reset,
    // NOT a phantom at a wrong offset). If the Sorted layer mistranslated the
    // sort position, or the Filtered layer failed to re-map into filtered
    // coordinates, the captured `start` would be wrong → RED.
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 1, len: 1 }],
        "the even insert (4) maps, through sort-position translation then filtered \
         re-map, to exactly one outer Inserted at filtered position 1"
    );
    assert_eq!(
        render(&filtered),
        vec![2, 4, 6, 8],
        "the row is rendered at its sorted-then-filtered position"
    );
    let _ = driver; // keep the driver handle alive for the duration
}
