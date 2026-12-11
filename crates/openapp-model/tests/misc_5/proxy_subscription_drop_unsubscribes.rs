//! W-43.2 WITNESS — dropping a proxy drops its stored inner `Subscription`,
//! which (RAII-by-field, DD-3 / INDEX DD2/DD3) **unregisters the proxy's
//! inner-listener** from the inner model. After the drop, 1000 inner-model writes
//! fire **zero** callbacks into the proxy's listener, and the inner model's
//! subscriber count returns to baseline.
//!
//! Card: p5m-43 (docs/build/phase5.0-Model/p5m-43-proxy-composition-and-subscription.md §4, W-43.2).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5 (W-43.2).
//!
//! # is_red = false (compile-then-behave)
//!
//! Before the proxies + `Subscription` land, this witness is a *compile error*
//! (the types do not exist), not a RED runtime state; once they compile it
//! behaves green **iff** the proxy stores its inner `Subscription` as a field so
//! its `Drop` unsubscribes (DD-3). It is the exact spy that catches a proxy that
//! leaks/forgets its inner `Subscription` (`INDEX.md:364-366` is_red=false
//! semantics). The model-layer mirror of `CRATES.md` Test 3 (`:2835`) and the
//! phase5.0-Async `STILL_ALIVE` drop-isolation precedent.
//!
//! # Two band-aid-immune observables (AP#15) — a real callback spy + the inner registry
//!
//! The behavior (store-the-inner-`Subscription`, drop-it-on-proxy-drop) is
//! proxy-agnostic (the deliverable says any proxy suffices; one witness mirrors
//! `CRATES.md` Test 3). This witness exercises BOTH a `SortedListModel` and a
//! `FilteredListModel` over the same shared inner, asserting:
//!
//! 1. **The proxy's would-bump spy `Cell<usize>` reads 0 across 1000 post-drop
//!    writes (the core observable — actual callback delivery, never a bool).**
//!    The spy rides on PRODUCTION code the proxy invokes *only while its
//!    inner-listener is subscribed*:
//!      - For `SortedListModel`: the comparator closes over an `Rc<Cell<usize>>`
//!        and bumps it on every invocation. The proxy invokes the comparator
//!        (`binary_search_by` → `compare_inner`) on every inner `Inserted` it
//!        processes. While the proxy lives, an inner `push` bumps the cell; after
//!        the proxy is dropped, the inner-listener is gone, so the comparator is
//!        never invoked again → the cell stays frozen at its pre-drop value
//!        across all 1000 post-drop writes.
//!      - For `FilteredListModel`: the predicate closes over an `Rc<Cell<usize>>`
//!        and bumps it on every invocation; the proxy invokes the predicate on
//!        every inner `Inserted` it processes (testing the new row against `F`).
//!
//!    The spy measures *callback delivery into the dropped proxy's listener*, so
//!    a proxy that merely returns a correct `len()` after drop cannot satisfy it.
//!
//! 2. **The inner model's subscriber count returns to baseline (DD-3
//!    drop-tombstones-the-entry; `listener_count` counts LIVE entries).** The inner fixture is built on the real p5m-01 `ListSubstrate`,
//!    which exposes a `#[doc(hidden)]` `listener_count()` accessor (the W-01.1 /
//!    W-02.1 count seam, INDEX gate item 10). A **sentinel spy subscriber** is
//!    registered alongside the proxy: it increments a `Cell` on every inner
//!    change, proving the inner model *is still firing* its remaining listeners
//!    after the proxy is gone — so a 0 on the proxy spy is "the proxy's listener
//!    was removed", not "the inner model stopped notifying".
//!
//! # Sequence
//!
//!   - capture baseline subscriber count (the sentinel + whatever the test holds);
//!   - construct the proxy → count == baseline + 1 (the proxy registered ONE
//!     inner listener);
//!   - DROP the proxy;
//!   - assert count == baseline (the proxy's entry was tombstoned by
//!     `Subscription::drop`; the live count excludes it immediately);
//!   - perform 1000 inner-model writes;
//!   - assert the proxy's would-bump spy `Cell` reads **0** across all 1000
//!     writes, while the sentinel spy fired 1000 times (the inner model is alive
//!     and writing; only the proxy's listener is gone).
//!
//! # Wrong-fixes this catches (card §4 / DD-3 is_red matrix)
//!
//!   - A proxy that subscribes but **does not store** the `Subscription` (lets it
//!     drop in the constructor): the inner listener is unsubscribed too early —
//!     the count-while-alive assertion is `baseline + 1` and fails immediately.
//!   - A proxy that stores the `Subscription` but whose `Drop` **leaks** it (e.g.
//!     `mem::forget`, or a still-live `Rc` clone of it): after the proxy is
//!     dropped the inner listener STAYS registered — the 1000 writes drive the
//!     proxy spy above 0 / the subscriber count never returns to baseline → RED.
//!   - The correct field-drop RAII (DD-3): count returns to baseline, spy reads
//!     0 → GREEN.
//!
//! # Greening mechanism
//!
//! Each proxy stores the inner `Subscription` as a struct field
//! (`SortedListModel::inner_sub`, `FilteredListModel::inner_sub`). Dropping the
//! proxy drops that field, whose `Subscription::drop` tombstones the entry's
//! alive flag in the inner model's registry — the live count excludes it
//! immediately and the next registry pass compacts it (`INDEX.md:124-171`
//! DD2/DD3; `CRATES.md:2802`). This card *observes* that mechanism; the
//! production lives in p5m-40/p5m-41.
//!
//! # The shared inner handle
//!
//! Each proxy owns its inner model privately. To fire genuine inner writes from
//! this integration test (and to read the inner subscriber count), the inner is
//! held behind a shared `Rc`-backed `SharedList` handle built on the real
//! `ListSubstrate` (the same `_for_test` seam `mapped_chained_translate_changes`
//! uses). The witness keeps one handle and hands the proxy a `clone()`; both name
//! the SAME registry, so the proxy subscribes into the registry the witness can
//! count.

use openapp_model::ModelChannels;
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{
    FilteredListModel, ListChange, ListModel, Notifier, SortedListModel, Subscription,
};

/// The shared inner core: a `Vec<i32>` backing + the real p5m-01 substrate (whose
/// `listener_count()` is the band-aid-immune subscriber-count accessor).
struct SharedListInner {
    rows: RefCell<Vec<i32>>,
    notifier: Notifier<ListChange>,
}

/// A thin `Rc`-backed shared handle over [`SharedListInner`]. Cloning yields
/// another handle to the SAME core (same data, same listener registry), so the
/// proxy subscribes into the registry the witness holds and can count.
#[derive(Clone)]
struct SharedList(Rc<SharedListInner>);

impl SharedList {
    fn new() -> Self {
        SharedList(Rc::new(SharedListInner {
            rows: RefCell::new(Vec::new()),
            notifier: Notifier::<ListChange>::new(),
        }))
    }

    /// Append one row, firing the real `ListChange::Inserted { start: old_len,
    /// len: 1 }` through the genuine `Notifier::notify` body to every registered
    /// listener (the proxy's inner-listener and the sentinel, while subscribed).
    fn push(&self, value: i32) {
        let start = self.0.rows.borrow().len();
        self.0.rows.borrow_mut().push(value);
        self.0
            .notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }

    /// The live count of listeners registered on the inner model — the
    /// band-aid-immune subscriber cardinality (INDEX gate item 10). Reads the
    /// real `ListSubstrate::listener_count()`.
    fn subscriber_count(&self) -> usize {
        self.0.notifier.listener_count()
    }
}

impl ListModel for SharedList {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.rows.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.rows.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for SharedList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier.clone()
    }
}

/// Number of post-drop inner writes (CRATES.md Test 3 / card §4: "1000 inner
/// writes fire zero callbacks").
const POST_DROP_WRITES: usize = 1000;

#[test]
fn sorted_proxy_drop_unsubscribes_inner_zero_callbacks_on_1000_writes() {
    let inner = SharedList::new();
    let driver = inner.clone(); // the witness's handle to the SAME core

    // ---- Sentinel spy: a plain subscriber that bumps on every inner change. ----
    // It proves the inner model is STILL firing after the proxy is dropped — so a
    // 0 on the proxy spy means "the proxy's listener was removed", not "the inner
    // stopped notifying". Held for the whole test.
    let sentinel_fires: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let sentinel_in = sentinel_fires.clone();
    let _sentinel: Subscription = inner.subscribe(move |_c: &ListChange| {
        sentinel_in.set(sentinel_in.get() + 1);
    });

    // Baseline subscriber count: only the sentinel is registered right now.
    let baseline = driver.subscriber_count();
    assert_eq!(
        baseline, 1,
        "baseline = just the sentinel subscriber (count = 1)"
    );

    // ---- The proxy spy: a comparator that bumps a Cell on every invocation. ----
    // `SortedListModel` invokes the comparator (binary_search_by -> compare_inner)
    // on every inner `Inserted` it processes — but ONLY while its inner-listener
    // is subscribed. After the proxy is dropped, the listener is gone, so the
    // comparator is never invoked again.
    let cmp_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let cmp_in = cmp_calls.clone();
    let order = move |a: &i32, b: &i32| -> Ordering {
        cmp_in.set(cmp_in.get() + 1);
        a.cmp(b)
    };

    // Construct the proxy over a CLONE of the shared handle. The proxy's
    // constructor subscribes ONE inner listener (DD-40a) → count rises to
    // baseline + 1. Seed a couple of rows first so the initial build registers
    // the listener over a non-empty model (the count assertion is what matters).
    driver.push(10);
    driver.push(20);
    let sentinel_after_seed = sentinel_fires.get();
    assert_eq!(
        sentinel_after_seed, 2,
        "the sentinel saw the two seed pushes"
    );

    let proxy: SortedListModel<SharedList> = SortedListModel::new(inner, order);
    assert_eq!(
        driver.subscriber_count(),
        baseline + 1,
        "while the proxy LIVES it has registered exactly ONE inner listener \
         (sentinel + proxy = baseline + 1)"
    );

    // The proxy is wired: an inner push while it lives drives the comparator
    // (proving the spy genuinely tracks the proxy's callback delivery).
    cmp_calls.set(0);
    driver.push(15); // even insert through the live proxy -> comparator runs
    assert!(
        cmp_calls.get() >= 1,
        "while the proxy lives, an inner push drives its comparator (callback delivered): \
         cmp_calls = {}",
        cmp_calls.get()
    );

    // ---- DROP the proxy. Its `inner_sub` field drops → inner unsubscribes. ----
    drop(proxy);

    // The entry was tombstoned by `Subscription::drop` (DD-3): the inner
    // LIVE subscriber count is back to baseline (only the sentinel remains).
    assert_eq!(
        driver.subscriber_count(),
        baseline,
        "after dropping the proxy the inner subscriber count returns to baseline \
         (the proxy's entry was tombstoned by Subscription::drop)"
    );

    // ---- 1000 post-drop inner writes → ZERO proxy callbacks. ----
    cmp_calls.set(0);
    let sentinel_before_burst = sentinel_fires.get();
    for k in 0..POST_DROP_WRITES {
        driver.push(k as i32);
    }

    // The CORE observable: the proxy's comparator (its callback's work) fired
    // exactly ZERO times across all 1000 writes — the dropped proxy's listener
    // received nothing.
    assert_eq!(
        cmp_calls.get(),
        0,
        "after the proxy is dropped, {POST_DROP_WRITES} inner writes must fire ZERO callbacks \
         into the proxy's inner-listener (its comparator must run 0 times); ran {} times — \
         a non-zero count is the signature of a leaked/forgotten inner Subscription",
        cmp_calls.get()
    );

    // The inner model IS alive and firing: the sentinel saw all 1000 writes. This
    // distinguishes "proxy unsubscribed" from "inner model went silent".
    assert_eq!(
        sentinel_fires.get() - sentinel_before_burst,
        POST_DROP_WRITES,
        "the inner model is still alive and notifying — the sentinel fired on every one of \
         the {POST_DROP_WRITES} post-drop writes (so the proxy spy's 0 is genuine \
         unsubscription, not a dead inner model)"
    );

    // And the subscriber count never crept back up during the burst.
    assert_eq!(
        driver.subscriber_count(),
        baseline,
        "the proxy did not re-register; the count stays at baseline through the burst"
    );
}

#[test]
fn filtered_proxy_drop_unsubscribes_inner_zero_callbacks_on_1000_writes() {
    // The behavior is proxy-agnostic (card §4); pin it on `FilteredListModel` too,
    // using the predicate as the would-bump spy.
    let inner = SharedList::new();
    let driver = inner.clone();

    let sentinel_fires: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let sentinel_in = sentinel_fires.clone();
    let _sentinel: Subscription = inner.subscribe(move |_c: &ListChange| {
        sentinel_in.set(sentinel_in.get() + 1);
    });

    let baseline = driver.subscriber_count();
    assert_eq!(baseline, 1, "baseline = just the sentinel subscriber");

    // The proxy spy: a predicate that bumps a Cell on every invocation.
    // `FilteredListModel` invokes the predicate on every inner `Inserted` it
    // processes (testing the new row against `F`) — only while subscribed.
    let pred_calls: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let pred_in = pred_calls.clone();
    let predicate = move |x: &i32| -> bool {
        pred_in.set(pred_in.get() + 1);
        x % 2 == 0
    };

    let proxy: FilteredListModel<SharedList, _> = FilteredListModel::new(inner, predicate);
    assert_eq!(
        driver.subscriber_count(),
        baseline + 1,
        "while the proxy LIVES it has registered exactly ONE inner listener"
    );

    // The proxy is wired: an inner push while it lives drives the predicate.
    pred_calls.set(0);
    driver.push(4); // even insert through the live proxy -> predicate runs
    assert!(
        pred_calls.get() >= 1,
        "while the proxy lives, an inner push drives its predicate (callback delivered): \
         pred_calls = {}",
        pred_calls.get()
    );

    // DROP the proxy → inner unsubscribes.
    drop(proxy);
    assert_eq!(
        driver.subscriber_count(),
        baseline,
        "after dropping the FilteredListModel the inner subscriber count returns to baseline"
    );

    // 1000 post-drop writes → ZERO predicate calls.
    pred_calls.set(0);
    let sentinel_before_burst = sentinel_fires.get();
    for k in 0..POST_DROP_WRITES {
        driver.push(k as i32);
    }
    assert_eq!(
        pred_calls.get(),
        0,
        "after the FilteredListModel is dropped, {POST_DROP_WRITES} inner writes must fire ZERO \
         callbacks into its inner-listener (the predicate must run 0 times); ran {} times",
        pred_calls.get()
    );
    assert_eq!(
        sentinel_fires.get() - sentinel_before_burst,
        POST_DROP_WRITES,
        "the inner model is still alive and notifying (sentinel fired on every post-drop write)"
    );
    assert_eq!(
        driver.subscriber_count(),
        baseline,
        "the count stays at baseline through the burst"
    );
}
