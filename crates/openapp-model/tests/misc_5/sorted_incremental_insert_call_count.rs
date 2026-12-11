//! W-40.1 WITNESS — an incremental inner `Inserted` into a `SortedListModel`
//! drives the comparator the **bounded `O(log N)`** number of times of a
//! binary-search insert — **NOT** the `Θ(N log N)` of a full re-sort.
//! Card: p5m-40 (docs/build/phase5.0-Model/p5m-40-sorted-list-model.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5 (W-40.1).
//!
//! # Band-aid-immune observable (AP#15) — a PRODUCTION comparator-call counter
//!
//! The comparator the proxy is built with closes over a shared
//! `Rc<Cell<usize>>` and **bumps it on every invocation** before returning the
//! real ordering. The counter therefore measures *actual comparator work done*,
//! threaded through the real `sort_by` (construction) and `binary_search_by`
//! (incremental insert) call sites inside `SortedListModel` — it is NOT a bool,
//! a return value, or a proxy for work.
//!
//!   1. Build a `VecModel<u32>` seeded with `N = 1024` rows and a
//!      `SortedListModel::new(inner, order)`.
//!   2. **Reset the counter to 0 AFTER construction** — the initial build's one
//!      full `sort_by` is expected and is NOT what we measure (DD-40a, §1.3).
//!   3. Perform **exactly ONE** inner mutation — `inner.push(v)` — which fires
//!      the proxy's inner-listener and drives the incremental insert path.
//!   4. Assert the counter is `<= ceil(log2 N) + C` (a small constant for the
//!      `binary_search_by` probe overhead + tie-break compare) — and explicitly
//!      assert it is **NOT `>= N`**.
//!
//! # Wrong-fixes this catches (card §4 is_red matrix)
//!
//!   - **Full re-sort on inner `Inserted`** (`indirection.sort_by(order)` per
//!     insert): one push drives the counter to `Θ(N log N)` ≫ `ceil(log2 N) + C`
//!     — and far past the `>= N` tripwire → RED.
//!   - **Linear scan to find the insert position** (`O(N)` comparisons): counter
//!     ≈ N ≥ N tripwire → RED.
//!   - **DD-40a binary-search insert**: counter is `ceil(log2 N) + C` → GREEN.
//!
//! is_red = true (conceptual) — GREEN against the DD-40a binary-search insert,
//! RED under a full re-sort or a linear scan.
//!
//! # Greening mechanism (traced end-to-end to the observable)
//!
//! `SortedListModel::new` builds the initial indirection with ONE `sort_by`
//! (allowed; not measured — the counter is reset after). The registered
//! inner-listener, on the inner `Inserted { start, len }`, shifts the stored
//! inner-indices then calls `binary_search_by` once per inserted row — `O(log
//! n)` comparator invocations — and `Vec::insert`s at the found outer position.
//! `len()`/`item()` never invoke the comparator, so they add nothing. There is
//! no second comparison path on `Inserted` (the only other `sort_by` is in
//! `new()` and on inner `Reset`), so the counter cannot be inflated by a hidden
//! re-sort.
//!
//! # How the witness fires a REAL inner mutation
//!
//! `SortedListModel` owns its inner model privately (DD-40a: the proxy is the
//! sole indirection authority — it exposes no inner-mutation method). To drive a
//! genuine inner `Inserted` from this integration test, the inner model is held
//! behind a **shared handle**: a thin `SharedVec` newtype wrapping
//! `Rc<VecModel<u32>>` that implements `ListModel` by delegating every method to
//! the inner `VecModel`. The witness keeps one `SharedVec` and hands the proxy a
//! `clone()` of it (same underlying `VecModel`, same listener registry). A
//! `push` on the witness's handle therefore fires the real inner `Inserted` into
//! the proxy's registered listener — exactly the production path, with no
//! test-only hook on `SortedListModel` itself. This is a legitimate custom
//! `ListModel` backing — precisely what the trait is designed to accept
//! (`docs/MODEL_VIEW.md:36`).

use std::cell::Cell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{ListModel, SortedListModel, VecModel};

/// A thin shared handle over a `VecModel<u32>`: `Rc<VecModel<u32>>` with a
/// `ListModel` impl that delegates to the inner model. Cloning yields another
/// handle to the **same** `VecModel` (same data, same listener registry), so a
/// mutation through one handle is observed by a listener registered through
/// another — the seam the witness uses to fire a real inner `Inserted` after the
/// proxy has subscribed.
#[derive(Clone)]
struct SharedVec(Rc<VecModel<u32>>);

impl SharedVec {
    fn from(items: Vec<u32>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
    }
    /// Append a row to the underlying `VecModel`, firing its real
    /// `ListChange::Inserted` to every registered listener (including the
    /// proxy's).
    fn push(&self, value: u32) {
        self.0.push(value);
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

/// Number of seed rows. A power of two keeps `ceil(log2 N)` exact (== 10).
const N: usize = 1024;

/// A generous constant slack over `ceil(log2 N)` covering `binary_search_by`'s
/// probe overhead + the tie-break compare. The point of the witness is the
/// *order of magnitude* gap to `>= N` (== 1024), so any small constant suffices;
/// `4` is comfortable and still ≪ N.
const C: usize = 4;

#[test]
fn one_incremental_insert_uses_logn_comparator_calls_not_a_full_resort() {
    // Seed a real inner model with N rows. Use a deterministic-but-unsorted
    // sequence so the initial build does real comparison work (which we do NOT
    // measure) and the single push below lands in the middle of the order.
    let seed: Vec<u32> = (0..N as u32)
        .map(|i| (i.wrapping_mul(2654435761)) % 1_000_000)
        .collect();
    let inner = SharedVec::from(seed);
    // A second handle to the SAME inner model, kept by the witness to fire the
    // inner mutation after the proxy has subscribed.
    let driver = inner.clone();

    // The PRODUCTION comparator-call counter: a shared cell the comparator bumps
    // on EVERY invocation before returning the real ordering. This is the
    // band-aid-immune observable — actual comparator work, not a bool.
    let calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let calls_in = calls.clone();
    let order = move |a: &u32, b: &u32| -> Ordering {
        calls_in.set(calls_in.get() + 1);
        a.cmp(b)
    };

    let sorted: SortedListModel<SharedVec> = SortedListModel::new(inner, order);

    // Sanity: the proxy is a permutation of the inner rows (drops nothing).
    assert_eq!(
        sorted.len(),
        N,
        "the sorted view is a permutation of all N inner rows"
    );

    // The initial full `sort_by` happened during construction and DID consume
    // comparator calls — that is expected and is NOT what we measure. Reset to 0.
    calls.set(0);

    // ----- EXACTLY ONE incremental inner insert -----
    //
    // Push one row through the shared driver handle. This fires the proxy's
    // inner-listener, which runs the DD-40a shift + `binary_search_by` +
    // `Vec::insert` path — O(log N) comparator calls, no full re-sort.
    let pushed: u32 = 500_000;
    driver.push(pushed);

    let observed = calls.get();
    let bound = (N as f64).log2().ceil() as usize + C; // ceil(log2 1024) + 4 == 14

    // The headline assertion: the single incremental insert used at most
    // `ceil(log2 N) + C` comparator calls — a binary-search insert, not a sort.
    assert!(
        observed <= bound,
        "ONE incremental insert must use <= ceil(log2 N)+C = {bound} comparator calls \
         (DD-40a binary-search insert); observed {observed}. A full re-sort would be \
         Theta(N log N) and a linear scan ~N — both far exceed this bound."
    );

    // The explicit tripwire: the count is NOWHERE NEAR N. A full re-sort
    // (Theta(N log N)) and a linear scan (~N) both trip this; a binary-search
    // insert is orders of magnitude below it.
    assert!(
        observed < N,
        "ONE incremental insert must use far fewer than N = {N} comparator calls; \
         observed {observed}. A count >= N is the signature of a full re-sort or a \
         linear scan (the named wrong-fixes)."
    );

    // The view is still a correct, complete permutation after the insert, and
    // the pushed value is present at its sorted position — proving the bounded
    // comparator work actually placed the row (not a no-op that trivially used
    // zero comparisons by skipping the insert).
    assert_eq!(
        sorted.len(),
        N + 1,
        "the insert grew the view by exactly one row"
    );
    let rendered: Vec<u32> = (0..sorted.len()).map(|o| sorted.item(o).unwrap()).collect();
    assert!(
        rendered.windows(2).all(|w| w[0] <= w[1]),
        "the view remains fully sorted after the incremental insert"
    );
    assert!(
        rendered.contains(&pushed),
        "the pushed value is present in the view (the insert was not a no-op)"
    );
    assert!(
        observed >= 1,
        "a non-degenerate insert into a populated view performs at least one compare"
    );
}
