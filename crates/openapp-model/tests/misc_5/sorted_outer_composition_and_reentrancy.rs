//! MTB-SORTED GAP WITNESSES — `SortedListModel` as the OUTER layer over a
//! Reset-emitting / offset-emitting proxy inner (gap-map entry #12), and the
//! synchronous-fire / independent-notifier re-entrancy contract of the outer
//! notifier (gap-map entry #13).
//!
//! # gap #12 — Sorted as the OUTER layer consuming PROXY-emitted changes
//!
//! `substrate_proxy_stack_matrix.rs` already drives the FIVE VecModel changes
//! through `Sorted<Filtered>`, `Sorted<Mapped>`, `Sorted<Chained>` and pins the
//! replay oracle. But its driver only mutates the SHARED VecModel — it never
//! drives a FILTERED PREDICATE FLIP, which is the one inner-proxy event that
//! reaches Sorted as a `ListChange::Reset` (a Filtered `flip_predicate` emits one
//! Reset). So the path "Sorted consumes an inner PROXY's Reset and downgrades it
//! to its own outer Reset with a correctly RE-SORTED sweep" is untested. This
//! witness drives a real signal-bound Filtered predicate flip UNDER a Sorted outer
//! layer and asserts Sorted emits exactly one outer Reset whose post-sweep equals
//! an independent "filter-then-sort" oracle.
//!
//! # gap #13 — synchronous fire + independent outer notifier (no re-entrancy trip)
//!
//! `SortedCore` documents (sorted.rs:116-120) a SEPARATE `Notifier` from the inner
//! model's, so the inner-notify pass and the outer-notify pass have independent
//! re-entrancy (`notifying`) flags. No bare-Sorted test pins that (a) an outer
//! listener fires SYNCHRONOUSLY inside the inner mutation call (before `push`
//! returns), reading a post-mutation snapshot; nor (b) that an outer listener can
//! itself read `item`/`len` of the sorted proxy during the callback without
//! tripping a re-entrancy guard; nor (c) that inner + outer listeners coexist
//! without a false re-entrant panic on the first translated emit.
//!
//! # Band-aid-immune observables (AP#15)
//!
//!   * #12: a real captured-change buffer on the OUTER Sorted proxy asserted to be
//!     EXACTLY `[Reset]` after the flip, PLUS the post-flip `full_sweep` compared
//!     against an independent `ref_sorted(ref_filtered(backing, new_pred), cmp)`
//!     oracle. A `ValueCapture` + `replay` confirms the emitted stream replays to
//!     the same view.
//!   * #13: a synchronous-fire spy that records, INSIDE the callback, both that it
//!     fired and the snapshot it observed (item(0)/len) — asserted to equal the
//!     post-mutation view, proving the notify happened synchronously with the
//!     indirection already mutated. A second case drives a push with BOTH inner and
//!     outer listeners and asserts no panic (the independent-flag claim).
//!
//! # Why the predicate-flip witnesses live in ONE `#[test]`
//!
//! The #12 witnesses are signal-bound (`Signal<F>` + `flip_predicate`). The
//! `openapp-signals` runtime is **thread-affine** (debug-mode `assert_main_thread`
//! pins the runtime to the first thread that touches it, process-wide —
//! `crates/openapp-signals/src/runtime.rs:41`). libtest runs a binary's `#[test]`s
//! across a worker-thread pool, so two signal-touching `#[test]`s in one binary
//! could land on different threads and trip the pin. The two predicate-flip
//! witnesses are therefore held as a SINGLE `#[test]`
//! (`sorted_over_filtered_predicate_flip_*`, sequential within one body) — exactly
//! one thread ever touches signals here. This mirrors the established precedent of
//! `filtered_flip_predicate_invariants.rs` / `filtered_predicate_change_emits_reset.rs`.
//! The #13 re-entrancy witnesses touch NO signals, so they remain separate
//! `#[test]`s.

use crate::common;
#[allow(unused_imports)]
use openapp_model::ModelChannels;

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{FilteredListModel, ListChange, ListModel, SortedListModel, VecModel};
use openapp_signals::Signal;

use common::{full_sweep, ref_filtered, ref_sorted, replay, CapturedChange, ValueCapture};

// ===========================================================================
// SharedVec<i32> — the shared source the Filtered inner subscribes into.
// ===========================================================================
#[derive(Clone)]
struct SharedVec(Rc<VecModel<i32>>);

impl SharedVec {
    fn from(items: Vec<i32>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
    }
    fn push(&self, v: i32) {
        self.0.push(v);
    }
    fn backing(&self) -> Vec<i32> {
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

type Pred = fn(&i32) -> bool;

/// A thin shared handle over `Rc<FilteredListModel<SharedVec, Pred>>`. It is the
/// Sorted proxy's inner model (delegating `ListModel`), and ALSO exposes
/// `flip_predicate` so the witness can drive a predicate flip — which the inner
/// Filtered emits as a `Reset` up into the Sorted outer layer.
#[derive(Clone)]
struct SharedFiltered(Rc<FilteredListModel<SharedVec, Pred>>);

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

fn ascending() -> impl FnMut(&i32, &i32) -> Ordering + 'static {
    |a: &i32, b: &i32| a.cmp(b)
}

fn asc_cmp(a: &i32, b: &i32) -> Ordering {
    a.cmp(b)
}

// ===========================================================================
// GAP #12 — Sorted<Filtered>: a Filtered predicate flip reaches Sorted as a
// Reset; Sorted downgrades it to exactly one outer Reset with a re-sorted sweep.
// ===========================================================================

/// SINGLE signal-touching `#[test]` (thread-affinity, see the module header): runs
/// both predicate-flip scenarios sequentially in one thread.
#[test]
fn sorted_over_filtered_predicate_flip_scenarios() {
    scenario_flip_emits_one_reset_and_resorts();
    scenario_incremental_insert_after_flip();
}

fn scenario_flip_emits_one_reset_and_resorts() {
    // Source [5, 2, 8, 3, 6, 1, 7, 4]. Filtered keeps `x > 4` initially → inner
    // (filtered) order [5, 8, 6, 7]. Sorted ascending over the filtered view →
    // [5, 6, 7, 8].
    let source = SharedVec::from(vec![5, 2, 8, 3, 6, 1, 7, 4]);
    let gt4: Pred = |x: &i32| *x > 4;
    let signal: Signal<Pred> = Signal::new(gt4);
    let filtered = SharedFiltered(Rc::new(FilteredListModel::with_signal_predicate(
        source.clone(),
        signal.clone(),
    )));
    let sorted: Rc<SortedListModel<SharedFiltered>> =
        Rc::new(SortedListModel::new(filtered.clone(), ascending()));

    // Pre-flip oracle: filter-then-sort of the backing under gt4.
    let pre = ref_sorted(&ref_filtered(&source.backing(), |x| *x > 4), asc_cmp);
    assert_eq!(pre, vec![5, 6, 7, 8]);
    assert_eq!(full_sweep(&*sorted), pre, "initial Sorted<Filtered> view");

    // Capture buffers on the OUTER Sorted proxy.
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub = sorted.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    let seed = full_sweep(&*sorted);
    let weak = Rc::downgrade(&sorted);
    let cap: ValueCapture<i32> = ValueCapture::new(&*sorted, move || match weak.upgrade() {
        Some(p) => full_sweep(&*p),
        None => Vec::new(),
    });

    // ----- THE FLIP -----
    // New predicate `x < 4` → filtered keeps [2, 3, 1] → sorted [1, 2, 3]. The
    // Filtered layer emits ONE inner Reset; Sorted must consume it and emit ONE
    // outer Reset with a re-sorted sweep.
    let lt4: Pred = |x: &i32| *x < 4;
    signal.set(lt4);
    openapp_signals::SignalRuntime::flush();

    // ORACLE 1 — the OUTER Sorted stream is EXACTLY one Reset (the Filtered Reset
    // was downgraded by Sorted to one outer Reset; not a passthrough, not a diff
    // storm, not silence).
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "the inner Filtered predicate-flip Reset is downgraded by the OUTER Sorted \
         to EXACTLY one outer Reset"
    );

    // ORACLE 2 — the post-flip Sorted sweep equals the independent filter-then-sort
    // oracle under the NEW predicate.
    let post = ref_sorted(&ref_filtered(&source.backing(), |x| *x < 4), asc_cmp);
    assert_eq!(post, vec![1, 2, 3]);
    assert_eq!(
        full_sweep(&*sorted),
        post,
        "Sorted re-sorted the re-filtered inner after the flip (filter-then-sort \
         oracle)"
    );

    // ORACLE 3 — the emitted outer stream replays to the post view.
    let captured: Vec<CapturedChange<i32>> = cap.captured();
    let replayed = replay(seed, &captured);
    assert_eq!(
        replayed, post,
        "the emitted outer Reset replays (with its captured post-image) to the \
         re-sorted view"
    );
}

/// After a predicate flip resets the Sorted<Filtered> view, a SUBSEQUENT inner
/// mutation (a push that passes the new predicate) is still translated
/// incrementally by Sorted into its sorted coordinates — proving the downgrade
/// left the proxy in a consistent state, not a wedged one.
fn scenario_incremental_insert_after_flip() {
    let source = SharedVec::from(vec![5, 2, 8, 3, 6]);
    let gt4: Pred = |x: &i32| *x > 4;
    let signal: Signal<Pred> = Signal::new(gt4);
    let filtered = SharedFiltered(Rc::new(FilteredListModel::with_signal_predicate(
        source.clone(),
        signal.clone(),
    )));
    let sorted: Rc<SortedListModel<SharedFiltered>> =
        Rc::new(SortedListModel::new(filtered.clone(), ascending()));
    assert_eq!(full_sweep(&*sorted), vec![5, 6, 8]); // gt4 passers sorted

    // Flip to `x < 6`: passers of [5,2,8,3,6] are [5,2,3] → sorted [2,3,5].
    let lt6: Pred = |x: &i32| *x < 6;
    signal.set(lt6);
    openapp_signals::SignalRuntime::flush();
    assert_eq!(full_sweep(&*sorted), vec![2, 3, 5]);

    // Now push 1 into the source: it passes `x < 6`, so it reaches Sorted (through
    // Filtered's incremental Inserted) and lands at the front of the sorted view.
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub = sorted.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    source.push(1);

    // The view incrementally gained 1 at the front (outer 0).
    assert_eq!(full_sweep(&*sorted), vec![1, 2, 3, 5]);
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 0, len: 1 }],
        "a post-flip inner insert that passes the new predicate is translated \
         incrementally by Sorted (proving the flip left the proxy consistent)"
    );
}

// ===========================================================================
// GAP #13 — synchronous fire + independent outer notifier (no re-entrancy trip).
// ===========================================================================

/// A bare `SortedListModel` outer listener fires SYNCHRONOUSLY inside the inner
/// mutation call: a single `push` produces exactly one callback whose
/// in-callback snapshot (item(0)/len, read THROUGH the sorted proxy) already
/// reflects the post-mutation, re-sorted view — proving the notify is synchronous
/// with the indirection already mutated (not deferred/queued).
#[test]
fn outer_listener_fires_synchronously_with_post_mutation_snapshot() {
    // We need to read the sorted proxy from inside its own listener, so the proxy
    // lives behind an `Rc` the closure can `Weak`-upgrade.
    let source = SharedVecU32::from(vec![10, 30]); // sorted [10, 30]
    let driver = source.clone();
    let sorted: Rc<SortedListModel<SharedVecU32>> =
        Rc::new(SortedListModel::new(source, |a: &u32, b: &u32| a.cmp(b)));
    assert_eq!(sweep_u32(&sorted), vec![10, 30]);

    // The synchronous-fire spy: records (fire_count, observed_snapshot) captured
    // INSIDE the callback by reading the sorted proxy live.
    let fires: Rc<RefCell<Vec<Vec<u32>>>> = Rc::new(RefCell::new(Vec::new()));
    let fires_in = fires.clone();
    let weak = Rc::downgrade(&sorted);
    let _sub = sorted.subscribe(move |_c: &ListChange| {
        // Read the sorted proxy's live snapshot from inside the callback. If the
        // notify were deferred/queued (fired after the mutation method returned),
        // OR if reading the proxy here tripped a re-entrancy guard, this would
        // observe a stale view or panic.
        if let Some(p) = weak.upgrade() {
            let snap: Vec<u32> = (0..p.len()).map(|o| p.item(o).unwrap()).collect();
            fires_in.borrow_mut().push(snap);
        }
    });

    // ONE push of 20 → it sorts between 10 and 30 (outer 1). The callback fires
    // synchronously INSIDE this call.
    driver.push(20);

    // Exactly one synchronous callback, whose observed snapshot is the FULL
    // post-mutation re-sorted view [10, 20, 30].
    assert_eq!(
        fires.borrow().len(),
        1,
        "exactly one synchronous outer callback per inner push"
    );
    assert_eq!(
        fires.borrow()[0],
        vec![10, 20, 30],
        "the in-callback snapshot already reflects the post-mutation re-sorted view \
         (the notify is synchronous with the indirection already mutated, not deferred)"
    );
    assert_eq!(sweep_u32(&sorted), vec![10, 20, 30]);
}

/// Inner AND outer listeners coexist: a push with BOTH a listener on the inner
/// source and a listener on the outer Sorted proxy fires both, with no false
/// re-entrant panic — pinning `SortedCore`'s SEPARATE-notifier design (the inner
/// notify pass and the outer notify pass have independent `notifying` flags).
#[test]
fn inner_and_outer_listeners_coexist_without_reentrancy_panic() {
    let source = SharedVecU32::from(vec![3, 1]); // sorted [1, 3]
    let driver = source.clone();
    let sorted: SortedListModel<SharedVecU32> =
        SortedListModel::new(source.clone(), |a: &u32, b: &u32| a.cmp(b));

    // A listener on the INNER source (fires on the raw inner change).
    let inner_fires = Rc::new(RefCell::new(0usize));
    let inner_in = inner_fires.clone();
    let _inner_sub = source.subscribe(move |_c: &ListChange| {
        *inner_in.borrow_mut() += 1;
    });

    // A listener on the OUTER Sorted proxy (fires on the translated outer change).
    // It is registered AFTER the proxy's own inner listener, so the proxy's inner
    // listener (which drives the OUTER notify) runs DURING the inner notify pass —
    // exactly the nesting that would trip a SHARED notifier's re-entrancy guard.
    let outer_fires = Rc::new(RefCell::new(0usize));
    let outer_in = outer_fires.clone();
    let _outer_sub = sorted.subscribe(move |_c: &ListChange| {
        *outer_in.borrow_mut() += 1;
    });

    // A single push: the inner notify pass fires the inner listener AND the
    // proxy's own inner listener, which (still inside the inner notify pass) drives
    // the proxy's SEPARATE outer notifier → the outer listener. With independent
    // flags this is fine; a shared notifier would self-trip and panic here.
    driver.push(2); // sorts between 1 and 3

    assert_eq!(*inner_fires.borrow(), 1, "the inner listener fired once");
    assert_eq!(
        *outer_fires.borrow(),
        1,
        "the outer listener fired once, nested inside the inner notify pass, with \
         NO re-entrancy panic (independent notifier flags — SortedCore's separate \
         Notifier design)"
    );
    assert_eq!(sweep_u32(&sorted), vec![1, 2, 3]);
}

// --- A u32 shared-handle seam for the re-entrancy tests (separate item type so
//     the comparator is a plain `u32` cmp). ---
#[derive(Clone)]
struct SharedVecU32(Rc<VecModel<u32>>);

impl SharedVecU32 {
    fn from(items: Vec<u32>) -> Self {
        SharedVecU32(Rc::new(VecModel::from(items)))
    }
    fn push(&self, v: u32) {
        self.0.push(v);
    }
}

impl ListModel for SharedVecU32 {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedVecU32 {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

fn sweep_u32(s: &SortedListModel<SharedVecU32>) -> Vec<u32> {
    (0..s.len()).map(|o| s.item(o).unwrap()).collect()
}
