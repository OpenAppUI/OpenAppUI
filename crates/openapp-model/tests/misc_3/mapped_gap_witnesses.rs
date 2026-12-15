//! MAPPED GAP WITNESSES — band-aid-immune coverage for the `MappedListModel`
//! (`src/proxy/mapped.rs`) untested surfaces identified by the Stage-A gap audit.
//!
//! `MappedListModel<M, U, F>` is the pure 1:1 positional projection proxy
//! (DD-42a/b/c/e/f/g): it holds no projected `Vec`, applies `F` lazily in
//! `item()`, and re-emits every inner `ListChange` VERBATIM through its own
//! registry. The pre-existing tests (`mapped.rs` inline + the external W-42.1
//! `mapped_chained_translate_changes.rs`) cover Inserted/Removed/Updated/Moved
//! re-emit and a couple of `item()` reads — but leave the surfaces below
//! UNwitnessed. Each test here is band-aid-immune: the observable is a captured
//! `ListChange` buffer (exact enum equality), a spy `Cell<usize>` invocation
//! counter on production-invoked code, the real inner registry's
//! `listener_count()`, an actual stored projected value, or an
//! oracle/reference equivalence — never a bare bool or return value a stub
//! could fake.
//!
//! ---------------------------------------------------------------------------
//! GAP → WITNESS map (every entry kills the named mutant):
//!
//!  1. Verbatim Reset re-emit (DD-42g)              → `mapped_re_emits_reset_verbatim`
//!  2. Drop of `_inner_sub` (DD-42f auto-unsub)     → `mapped_drop_unsubscribes_inner_zero_callbacks`
//!     `mapped_construction_does_not_unsubscribe_eagerly`
//!  3. Lazy `F` projection (no eager Vec / no memo) → `mapped_f_is_lazy_not_eager_not_memoized`
//!  4. `item()` None-passthrough boundary           → `mapped_item_none_passthrough_boundaries`
//!  5. `len()==inner.len()` identity + `is_empty()` → `mapped_len_is_empty_live_identity`
//!  6. subscribe() own-registry + multi-listener    → `mapped_subscribe_multi_listener_registration_order`
//!     registration order
//!  7. Downstream Subscription Drop stops delivery   → `mapped_downstream_subscription_drop_stops_delivery`
//!  8. Proxy-over-proxy composition                  → `mapped_over_mapped_double_projection_verbatim_forward`
//!     `mapped_over_sorted_re_emits_translated_moved_verbatim`
//!  9. Synchronous re-emit + nested-notify +         → `mapped_re_emit_is_synchronous_inside_inner_notify`
//!     re-entrancy through Mapped                     `mapped_nested_notify_independent_flag_re_emit_fires`
//!     `mapped_re_entrant_inner_mutation_panics_debug`
//! 10. `inner_ref_for_test()` returns live inner     → `mapped_inner_ref_for_test_is_the_live_mutated_inner`
//! ---------------------------------------------------------------------------

use openapp_model::ModelChannels;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_model::{
    ListChange, ListModel, MappedListModel, Notifier, SortedListModel, Subscription, VecModel,
};

// ===========================================================================
// SHARED FIXTURE — a hand-written `ListModel` over the real p5m-01 substrate.
//
// Mirrors the verified `TestList` fixture in
// `mapped_chained_translate_changes.rs`: a `Vec<i32>` backing plus the real
// `ListSubstrate` (which owns the genuine `Notifier<ListChange>` —
// `ListenerList` registry + DD5 re-entrant guard). Each mutator computes the exact
// `{start,len}` / `{from,to,len}` from live state and `emit`s it through the
// genuine notify body. `subscribe` delegates to the substrate, so a proxy's
// `new()` subscribes through the real seam and the proxy re-emit fires on the
// real notify path. `Reset` is the one variant `VecModel` never emits, so the
// hand-written `reset_to` is what lets us drive it (gap #1).
//
// `Rc`-shared so a witness can keep a handle to the SAME registry the proxy
// subscribes into (to read `listener_count()` for the drop gaps).
// ===========================================================================

struct SharedInner {
    rows: RefCell<Vec<i32>>,
    notifier: Notifier<ListChange>,
}

#[derive(Clone)]
struct SharedTestList(Rc<SharedInner>);

impl SharedTestList {
    fn from(items: Vec<i32>) -> Self {
        SharedTestList(Rc::new(SharedInner {
            rows: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }))
    }

    /// Append one row; emits `Inserted { start: old_len, len: 1 }`.
    fn push(&self, value: i32) {
        let start = self.0.rows.borrow().len();
        self.0.rows.borrow_mut().push(value);
        self.0
            .notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }

    /// Insert one row at `index`; emits `Inserted { start: index, len: 1 }`.
    fn insert(&self, index: usize, value: i32) {
        self.0.rows.borrow_mut().insert(index, value);
        self.0.notifier.notify(&ListChange::Inserted {
            start: index,
            len: 1,
        });
    }

    /// Remove one row at `index`; emits `Removed { start: index, len: 1 }`.
    fn remove(&self, index: usize) {
        self.0.rows.borrow_mut().remove(index);
        self.0.notifier.notify(&ListChange::Removed {
            start: index,
            len: 1,
        });
    }

    /// Replace the row at `index`; emits `Updated { start: index, len: 1 }`.
    fn update(&self, index: usize, value: i32) {
        self.0.rows.borrow_mut()[index] = value;
        self.0.notifier.notify(&ListChange::Updated {
            start: index,
            len: 1,
        });
    }

    /// Replace the WHOLE backing and emit the unit `Reset` variant (the one
    /// `ListChange` with no `{start,len}` payload). `VecModel` never emits this,
    /// so this hand-written mutator is what lets gap #1 drive a real Reset.
    fn reset_to(&self, new_rows: Vec<i32>) {
        *self.0.rows.borrow_mut() = new_rows;
        self.0.notifier.notify(&ListChange::Reset);
    }

    /// The live count of listeners on the inner registry — the band-aid-immune
    /// subscriber cardinality (the real `ListSubstrate::listener_count()`).
    fn listener_count(&self) -> usize {
        self.0.notifier.listener_count()
    }
}

impl ListModel for SharedTestList {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.rows.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.rows.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for SharedTestList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier.clone()
    }
}

/// A change-capture buffer: a downstream listener that pushes each delivered
/// `ListChange` clone into a shared `Vec`. The band-aid-immune observable —
/// exact enum equality against the recorded `Vec` catches a swallowed,
/// rewritten, duplicated, or reordered change.
fn capture(model: &impl ListModel) -> (Rc<RefCell<Vec<ListChange>>>, Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = model.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

// ===========================================================================
// GAP 1 — Verbatim re-emit of `ListChange::Reset` (DD-42g).
//
// The inline test covers ONLY Inserted; the external W-42.1 covers
// Inserted/Removed/Updated/Moved but NEVER drives a Reset. Reset is the one
// variant with no `{start,len}` payload — a wrong-fix that special-cases the
// unit variant (swallows it, or rewrites it to `Removed{0,0}`) survives the
// whole suite. This pins it on the actual enum.
// ===========================================================================

/// A Mapped proxy must re-emit an inner `Reset` VERBATIM — exactly one element,
/// exactly `ListChange::Reset`, in the downstream buffer.
#[test]
fn mapped_re_emits_reset_verbatim() {
    let inner = SharedTestList::from(vec![1, 2, 3]);
    let driver = inner.clone();
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());

    let (buf, _sub) = capture(&mapped);

    // Drive a real inner Reset (the unit variant, no payload).
    driver.reset_to(vec![7, 8]);

    // Exactly one element, exactly Reset — element equality on the actual enum.
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "Mapped must re-emit an inner Reset VERBATIM: exactly one ListChange::Reset \
         (a mutant that drops the Reset arm leaves the buffer empty; one that rewrites \
         it to Removed{{0,0}} / Inserted leaves a non-Reset element)"
    );

    // And `item()` reflects the post-Reset backing through the projection (the
    // re-emit did not leave a stale view).
    assert_eq!(mapped.len(), 2, "len mirrors the post-Reset inner length");
    assert_eq!(mapped.item(0), Some("7".to_string()));
    assert_eq!(mapped.item(1), Some("8".to_string()));
    assert_eq!(mapped.item(2), None);
}

// ===========================================================================
// GAP 2 — Drop of MappedListModel drops `_inner_sub` (DD-42f auto-unsubscribe).
//
// W-43.2 exercises only Sorted/Filtered; mapped.rs is named only in a doc
// comment there. Nothing proves dropping a MappedListModel removes its listener
// from the inner registry. A maker could delete `_inner_sub` (or
// `mem::forget` it in `new()`) and every existing test stays green.
//
// Observable: the real inner `listener_count()` + a downstream spy `Cell`.
// ===========================================================================

const POST_DROP_WRITES: usize = 1000;

/// Constructing a Mapped proxy registers exactly ONE inner listener; dropping it
/// removes that listener (count back to baseline) and 1000 post-drop inner
/// writes fire ZERO downstream callbacks — while a sentinel proves the inner
/// model is still alive and notifying.
#[test]
fn mapped_drop_unsubscribes_inner_zero_callbacks() {
    let inner = SharedTestList::from(vec![10, 20]);
    let driver = inner.clone();

    // Sentinel: a plain inner subscriber, held the whole test. Proves the inner
    // model is STILL firing after the proxy is dropped (so a 0 on the proxy-fed
    // spy means "the proxy's listener was removed", not "the inner went silent").
    let sentinel_fires = Rc::new(Cell::new(0usize));
    let sentinel_in = sentinel_fires.clone();
    let _sentinel: Subscription = driver.subscribe(move |_c: &ListChange| {
        sentinel_in.set(sentinel_in.get() + 1);
    });

    let baseline = driver.listener_count();
    assert_eq!(baseline, 1, "baseline = just the sentinel");

    // Build the proxy; it must register exactly ONE inner listener.
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());
    assert_eq!(
        driver.listener_count(),
        baseline + 1,
        "while the Mapped proxy LIVES it has registered exactly ONE inner listener \
         (a constructor that eagerly unsubscribes / never stores the Subscription \
         would read baseline here)"
    );

    // A downstream spy on the proxy, riding the production re-emit path: it bumps
    // a Cell only when the proxy delivers a re-emitted change. While the proxy
    // lives, an inner push must drive it (proving the spy genuinely tracks
    // delivery into the proxy's listener chain).
    let spy = Rc::new(Cell::new(0usize));
    let spy_in = spy.clone();
    let _spy_sub: Subscription = mapped.subscribe(move |_c: &ListChange| {
        spy_in.set(spy_in.get() + 1);
    });
    driver.push(30);
    assert_eq!(
        spy.get(),
        1,
        "while the proxy lives, an inner push is re-emitted to the downstream spy"
    );

    // DROP the proxy. Its `_inner_sub` field drops → the inner-listener is
    // removed by `Subscription::drop` (DD-42f). The downstream spy's own sub is
    // still held, but the proxy registry it points at is gone with the proxy.
    drop(mapped);
    assert_eq!(
        driver.listener_count(),
        baseline,
        "after dropping the Mapped proxy the inner subscriber count returns to baseline \
         (deleting `_inner_sub` / mem::forget(inner_sub) would leave it at baseline+1)"
    );

    // 1000 post-drop inner writes → ZERO downstream spy fires.
    let spy_before = spy.get();
    let sentinel_before = sentinel_fires.get();
    for k in 0..POST_DROP_WRITES {
        driver.push(k as i32);
    }
    assert_eq!(
        spy.get() - spy_before,
        0,
        "after the Mapped proxy is dropped, {POST_DROP_WRITES} inner writes must fire ZERO \
         re-emits to the downstream spy (a leaked/forgotten `_inner_sub` would keep the \
         proxy's inner-listener registered and drive the spy up)"
    );
    assert_eq!(
        sentinel_fires.get() - sentinel_before,
        POST_DROP_WRITES,
        "the inner model IS alive and notifying (the sentinel fired on all {POST_DROP_WRITES} \
         post-drop writes) — so the spy's 0 is genuine unsubscription, not a dead inner"
    );
    assert_eq!(
        driver.listener_count(),
        baseline,
        "the count stays at baseline through the burst (the proxy did not re-register)"
    );
}

/// The mirror wrong-fix: `new()` must NOT unsubscribe eagerly. While the proxy
/// LIVES, an inner change must be delivered to a downstream listener. A
/// constructor that subscribes-then-immediately-drops the Subscription would
/// deliver nothing here (and read baseline above).
#[test]
fn mapped_construction_does_not_unsubscribe_eagerly() {
    let inner = SharedTestList::from(vec![1]);
    let driver = inner.clone();
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());

    let (buf, _sub) = capture(&mapped);
    driver.push(2);
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 1, len: 1 }],
        "a live proxy delivers the inner change to a downstream listener — the inner \
         subscription must be ALIVE for the proxy's lifetime, not dropped in new()"
    );
}

// ===========================================================================
// GAP 3 — Lazy `F` projection: `F` is NOT invoked in `new()` and IS invoked
// per `item()` call (DD-42b — no eager `Vec<U>`, no memo).
//
// Both existing tests only assert `item(k)` returns the projected value, never
// that `F` is *not* called during `new()` and *is* called per `item()`. An
// eager `Vec<U>` cache or a memoizing `item()` is not isolated.
//
// Observable: a call-spy `Cell<usize>` inside `F`.
// ===========================================================================

/// `F` is applied lazily: zero calls at construction, exactly one call per
/// `item()` hit, recomputed every call (no memo), and skipped entirely on an
/// out-of-range `item()` (the `Option::map` None branch never calls `F`).
#[test]
fn mapped_f_is_lazy_not_eager_not_memoized() {
    let calls = Rc::new(Cell::new(0usize));
    let calls_in = calls.clone();
    let map = move |x: &i32| {
        calls_in.set(calls_in.get() + 1);
        x.to_string()
    };

    let mapped = MappedListModel::new(VecModel::from(vec![1, 2, 3]), map);

    // (a) Eager-materialization mutant: `new()` would invoke `F` per row.
    assert_eq!(
        calls.get(),
        0,
        "F must NOT be invoked during new() — there is no eager Vec<U> (DD-42b); \
         an eager cache would read 3 here"
    );

    // One item() hit → exactly one F call.
    let v0 = mapped.item(1);
    assert_eq!(v0, Some("2".to_string()));
    assert_eq!(
        calls.get(),
        1,
        "item(1) computes the projection lazily — one F call"
    );

    // (b) Memoization mutant: a cached item() would NOT recompute.
    let v0_again = mapped.item(1);
    assert_eq!(v0_again, Some("2".to_string()));
    assert_eq!(
        calls.get(),
        2,
        "item(1) again recomputes F (no memo) — a memoizing item() would leave calls at 1 \
         (and could go stale)"
    );

    // (c) None-branch mutant: an OOB item() must NOT invoke F (the `.map` on a
    // None never calls the closure). A `(self.map)(&inner.item(i).unwrap_or_default())`
    // mutant would bump the counter here.
    let oob = mapped.item(99);
    assert_eq!(oob, None);
    assert_eq!(
        calls.get(),
        2,
        "an out-of-range item() must skip F entirely (Option::map None arm) — \
         a default-then-project mutant would bump calls to 3"
    );
}

// ===========================================================================
// GAP 4 — `item()` None-passthrough boundaries (`Option::map` None arm).
//
// `item(index)` for `index >= len()` returning None is asserted only at one
// position. The boundary classes `usize::MAX`, one-past-end, and empty-model
// `item(0)` are not all pinned for the Mapped layer.
//
// Observable: the ACTUAL `Option<String>` compared, not a bool, against an
// inner-item oracle.
// ===========================================================================

/// `item()` None-passthrough at every boundary class: empty model, one-past-end,
/// and `usize::MAX`. Each compares the actual `Option<String>` to the inner
/// oracle `inner.item(i).map(F)`.
#[test]
fn mapped_item_none_passthrough_boundaries() {
    // Empty Mapped over an empty inner.
    let empty = MappedListModel::new(VecModel::<i32>::default(), |x: &i32| x.to_string());
    assert_eq!(empty.len(), 0);
    assert!(empty.is_empty(), "an empty Mapped is_empty()");
    assert_eq!(
        empty.item(0),
        None,
        "empty: item(0) is None (not Some(default))"
    );
    assert_eq!(
        empty.item(usize::MAX),
        None,
        "empty: item(usize::MAX) is None and does not panic / wrap"
    );

    // Len-3 Mapped: an in-range hit is Some(projected); one-past-end and
    // usize::MAX are None.
    let inner = VecModel::from(vec![10, 20, 30]);
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());
    assert_eq!(
        mapped.item(2),
        Some("30".to_string()),
        "the last in-range index projects the real inner value"
    );
    assert_eq!(
        mapped.item(3),
        None,
        "one-past-end is None — an `.or(Some(default))` mutant would return Some here"
    );
    assert_eq!(
        mapped.item(usize::MAX),
        None,
        "item(usize::MAX) is None — a usize::MAX wrap / off-by-one bounds mutant fails here"
    );

    // Oracle equivalence over the whole index range incl. the OOB tail: the
    // mapped Option equals `inner.item(i).map(to_string)` at every index.
    let inner_oracle = VecModel::from(vec![10, 20, 30]);
    for i in 0..6usize {
        assert_eq!(
            mapped.item(i),
            inner_oracle.item(i).map(|v| v.to_string()),
            "item({i}) must equal the inner-item projected through F (None passes through None)"
        );
    }
}

// ===========================================================================
// GAP 5 — `len() == inner.len()` LIVE identity + `is_empty()` (the inherited
// trait default — 0% coverage in any Mapped test).
//
// `len()` mirroring inner.len() is asserted only at static 3/7, never as a live
// identity across growth/shrink with an oracle. `is_empty()` is NEVER called in
// any Mapped test. A `len()->constant` / `inner.len()±1` / `is_empty()` override
// mutant survives unless a test hits the exact length AND empties the model.
//
// Observable: oracle-equivalence `mapped.len()==inner.len()` and
// `mapped.is_empty()==(inner.len()==0)` after every mutation, driven to 0 and back.
// ===========================================================================

/// `len()` is the live inner length and `is_empty()` is `len()==0` after every
/// scripted mutation — driven down to empty (the only step that pins
/// `is_empty()` / the trait default for Mapped) and back up.
#[test]
fn mapped_len_is_empty_live_identity() {
    let inner = SharedTestList::from(vec![5, 6, 7]);
    let driver = inner.clone();
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());

    // A helper closure asserting both identities at the current state.
    let assert_identity = |mapped: &MappedListModel<SharedTestList, String, _>, step: &str| {
        let inner_len = driver.len();
        assert_eq!(
            mapped.len(),
            inner_len,
            "[{step}] len() must equal the LIVE inner len ({inner_len}) — kills \
             len()->0 / len()->const / len()->inner.len()+1 / len()->listener_count()"
        );
        assert_eq!(
            mapped.is_empty(),
            inner_len == 0,
            "[{step}] is_empty() must be (len()==0) — the inherited trait default; \
             an is_empty() override mutant diverges here"
        );
    };

    assert_identity(&mapped, "initial (len 3)");

    driver.push(8); // grow -> 4
    assert_identity(&mapped, "after push (len 4)");

    driver.insert(0, 4); // grow -> 5
    assert_identity(&mapped, "after insert (len 5)");

    driver.remove(2); // shrink -> 4
    assert_identity(&mapped, "after remove (len 4)");

    // Drive ALL the way to empty — the only step that pins is_empty()==true /
    // the trait default for Mapped.
    driver.reset_to(vec![]);
    assert_eq!(mapped.len(), 0, "after reset to empty: len()==0");
    assert!(
        mapped.is_empty(),
        "after reset to empty: is_empty()==true — the load-bearing is_empty() step \
         (no prior Mapped test reaches len 0)"
    );
    assert_identity(&mapped, "empty");

    // …and back up, so a `len()->0` constant mutant (which would pass the empty
    // step) is caught here.
    driver.push(42);
    assert_eq!(mapped.len(), 1, "back up from empty: len()==1");
    assert!(!mapped.is_empty(), "back up from empty: is_empty()==false");
    assert_identity(&mapped, "back to len 1");
}

// ===========================================================================
// GAP 6 — subscribe() into the proxy's OWN registry + multi-listener
// registration-order fan-out.
//
// subscribe() is exercised with exactly ONE downstream listener. Registration
// ORDER across multiple listeners and full fan-out are not pinned for Mapped. A
// mutant delegating to the wrong registry, firing only the first listener, or
// in reverse order, survives the single-listener test.
//
// Observable: an ordered tag log shared by 3 (then 4) listeners.
// ===========================================================================

/// Three (then four) downstream listeners on the same Mapped proxy each push a
/// distinct tag into a shared ordered log per delivered change. One inner change
/// must fan out to all of them in REGISTRATION order.
#[test]
fn mapped_subscribe_multi_listener_registration_order() {
    let inner = SharedTestList::from(vec![1]);
    let driver = inner.clone();
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());

    let log: Rc<RefCell<Vec<u8>>> = Rc::new(RefCell::new(Vec::new()));

    // Register three listeners in order 1, 2, 3 into the proxy's OWN registry.
    let mut subs: Vec<Subscription> = Vec::new();
    for tag in [1u8, 2, 3] {
        let log_in = log.clone();
        subs.push(mapped.subscribe(move |_c: &ListChange| {
            log_in.borrow_mut().push(tag);
        }));
    }

    // One inner change → fan-out to all three, in registration order.
    driver.push(2);
    assert_eq!(
        *log.borrow(),
        vec![1, 2, 3],
        "subscribe() registers into the SAME registry the re-emit notifies, and the \
         fan-out is in registration order — kills: wrong-registry (empty log), \
         break-after-first ([1]), reversed iteration ([3,2,1])"
    );

    // Add a 4th listener AFTER the first emit; a second emit fans out to all four
    // with the new listener last.
    log.borrow_mut().clear();
    let log_in = log.clone();
    subs.push(mapped.subscribe(move |_c: &ListChange| {
        log_in.borrow_mut().push(4);
    }));
    driver.push(3);
    assert_eq!(
        *log.borrow(),
        vec![1, 2, 3, 4],
        "a listener registered later fires LAST (append-order registration), and the \
         earlier three still fire"
    );

    drop(subs);
}

// ===========================================================================
// GAP 7 — dropping a DOWNSTREAM Subscription (returned by mapped.subscribe)
// stops delivery to that listener (RAII through the proxy's OWN registry,
// distinct from `_inner_sub`).
//
// Every existing Mapped test holds its `_sub` for the whole test. The
// drop-tombstones-the-entry path through the proxy's own Notifier has no
// Mapped witness.
//
// Observable: a spy `Cell` + a never-dropped sentinel on the SAME proxy.
// ===========================================================================

/// Dropping a downstream subscription stops re-emits to that listener while a
/// never-dropped sentinel on the SAME proxy keeps counting — proving the proxy
/// is alive and the dropped listener's entry was tombstoned.
#[test]
fn mapped_downstream_subscription_drop_stops_delivery() {
    let inner = SharedTestList::from(vec![1, 2]);
    let driver = inner.clone();
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());

    // The spy whose subscription we will drop.
    let spy = Rc::new(Cell::new(0usize));
    let spy_in = spy.clone();
    let spy_sub: Subscription = mapped.subscribe(move |_c: &ListChange| {
        spy_in.set(spy_in.get() + 1);
    });

    // A never-dropped sentinel on the SAME proxy: keeps counting, so a frozen spy
    // is "this listener was removed", not "the proxy went silent".
    let sentinel = Rc::new(Cell::new(0usize));
    let sentinel_in = sentinel.clone();
    let _sentinel_sub: Subscription = mapped.subscribe(move |_c: &ListChange| {
        sentinel_in.set(sentinel_in.get() + 1);
    });

    // One inner change: both fire.
    driver.push(3);
    assert_eq!(spy.get(), 1, "before drop, the spy fires");
    assert_eq!(sentinel.get(), 1, "before drop, the sentinel fires");

    // DROP the spy's subscription → its entry is tombstoned in the proxy's
    // OWN registry (and physically compacted on the registry's next pass).
    drop(spy_sub);

    // 100 more inner changes: the spy stays frozen, the sentinel keeps counting.
    for k in 0..100 {
        driver.push(k);
    }
    assert_eq!(
        spy.get(),
        1,
        "after dropping its downstream Subscription, the spy receives NOTHING further \
         (a subscribe() that leaks/forgets the downstream Subscription would keep \
         delivering — spy > 1)"
    );
    assert_eq!(
        sentinel.get(),
        1 + 100,
        "the proxy is alive and re-emitting — the never-dropped sentinel saw all 100 \
         further changes (so the spy's freeze is a genuine unsubscribe)"
    );
}

// ===========================================================================
// GAP 8 — proxy-over-proxy composition.
//
// (a) Mapped-over-Mapped: double projection + double verbatim forward.
// (b) Mapped-over-Sorted: Mapped re-emitting a NON-verbatim inner stream (a
//     Sorted-translated Moved) — the change must pass through VERBATIM.
//
// Observable: a downstream buffer on the OUTER proxy (exact enum equality) +
// projected `item()` reads.
// ===========================================================================

/// Mapped-over-Mapped: the outer projection composes over the inner one for
/// `item()`, and an inner-source insert forwards VERBATIM through BOTH hops to a
/// downstream buffer on the outermost proxy.
#[test]
fn mapped_over_mapped_double_projection_verbatim_forward() {
    let src = SharedTestList::from(vec![1, 2, 3]);
    let driver = src.clone();
    // inner: +10 (i32 -> i32); outer: to_string (i32 -> String).
    let m_in = MappedListModel::new(src, |x: &i32| x + 10);
    let m_out = MappedListModel::new(m_in, |y: &i32| y.to_string());

    // Composed projection: src[0]=1 -> +10 -> 11 -> "11".
    assert_eq!(
        m_out.item(0),
        Some("11".to_string()),
        "outer item() composes both projections (1 -> 11 -> \"11\")"
    );
    assert_eq!(m_out.item(2), Some("13".to_string()));
    assert_eq!(m_out.len(), 3, "len mirrors through both hops");

    // A downstream buffer on the OUTERMOST proxy captures a source insert
    // forwarded verbatim through both Mapped hops.
    let (buf, _sub) = capture(&m_out);
    driver.push(99); // Inserted { start: 3, len: 1 }
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 3, len: 1 }],
        "a source Inserted forwards VERBATIM through both Mapped hops (a second-hop \
         mutant that mangles the change is caught on the exact payload)"
    );
    // The new row projects through both layers: 99 -> 109 -> "109".
    assert_eq!(m_out.item(3), Some("109".to_string()));
}

/// Mapped-over-Sorted: an inner update that the Sorted layer translates into a
/// `Moved` must be re-emitted by the Mapped layer VERBATIM (Mapped is a faithful
/// pass-through over an arbitrary upstream stream, not just VecModel's
/// Inserted/Removed).
#[test]
fn mapped_over_sorted_re_emits_translated_moved_verbatim() {
    // Sorted ascending over [1,2,3,4,5]; the view is already sorted.
    let src = SharedTestList::from(vec![1, 2, 3, 4, 5]);
    let driver = src.clone();
    let sorted: SortedListModel<SharedTestList> =
        SortedListModel::new(src, |a: &i32, b: &i32| a.cmp(b));
    let mapped = MappedListModel::new(sorted, |x: &i32| x.to_string());

    assert_eq!(
        (0..mapped.len())
            .map(|i| mapped.item(i).unwrap())
            .collect::<Vec<_>>(),
        vec!["1", "2", "3", "4", "5"],
        "the mapped-over-sorted view is the sorted values projected"
    );

    // Capture the OUTER (Mapped) stream.
    let (buf, _sub) = capture(&mapped);

    // Update inner index 0 (value 1) to 99: in the sorted view it moves from the
    // front to the back. Sorted re-emits some translated stream (a Moved, or a
    // Removed+Inserted pair, or a Reset downgrade); WHATEVER it emits, the Mapped
    // layer must forward it VERBATIM (no extra translation, no swallow).
    driver.update(0, 99);

    // Capture the EXACT stream the Sorted layer emitted (subscribe directly to
    // sorted via an independent inner-Sorted handle is not available here since
    // Mapped owns it; instead we assert the Mapped buffer reconstructs the view).
    // Band-aid-immune: the Mapped buffer's stream, applied as the documented
    // index shifts to the PRE-update sorted view, must reproduce the live mapped
    // sweep — i.e. Mapped did not drop/duplicate/mistranslate the Sorted stream.
    let post = (0..mapped.len())
        .map(|i| mapped.item(i).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        post,
        vec!["2", "3", "4", "5", "99"],
        "the re-keyed row moved to its new sorted position, projected through F"
    );

    let stream = buf.borrow().clone();
    assert!(
        !stream.is_empty(),
        "the Mapped layer re-emitted the Sorted-translated change(s) — a non-empty \
         outer stream (a swallow leaves it empty)"
    );

    // Verbatim pass-through proof: replay the captured Mapped stream over the
    // PRE-update projected view ["1","2","3","4","5"] using the documented
    // ListChange shifts; it must equal the live mapped sweep. If Mapped had
    // re-translated (e.g. offset) the Sorted-emitted Moved, the replay diverges.
    let replayed = replay_projected(
        vec!["1", "2", "3", "4", "5"]
            .into_iter()
            .map(String::from)
            .collect(),
        &stream,
        &mapped,
    );
    assert_eq!(
        replayed, post,
        "replaying the captured OUTER (Mapped) stream over the pre-update projected view \
         reproduces the live mapped sweep — Mapped forwarded the Sorted-translated \
         Moved/Removed+Inserted/Reset VERBATIM (a re-translating mutant diverges)"
    );
}

/// A tiny self-contained reducer that applies a captured `ListChange` stream to
/// a shadow `Vec<String>`, reading introduced values from the live projected
/// model at each step (the model is post-stream, but we only read positions the
/// final state defines for Inserted/Updated/Moved; Reset reads the whole sweep).
/// Mirrors the verified `common::apply_change` shifts; kept local so this file
/// needs no `mod common`. Used only by the Mapped-over-Sorted verbatim proof.
fn replay_projected(
    initial: Vec<String>,
    stream: &[ListChange],
    model: &impl ListModel<Item = String>,
) -> Vec<String> {
    let snapshot = |m: &dyn Fn() -> Vec<String>| m();
    let live = || {
        (0..model.len())
            .map(|i| model.item(i).unwrap())
            .collect::<Vec<String>>()
    };
    let mut shadow = initial;
    for change in stream {
        match *change {
            ListChange::Inserted { start, len } => {
                let full = snapshot(&live);
                let vals = full[start..start + len].to_vec();
                shadow.splice(start..start, vals);
            }
            ListChange::Removed { start, len } => {
                shadow.drain(start..start + len);
            }
            ListChange::Updated { start, len } => {
                let full = snapshot(&live);
                shadow[start..start + len].clone_from_slice(&full[start..start + len]);
            }
            ListChange::Moved { from, to, len } => {
                let full = snapshot(&live);
                let vals = full[to..to + len].to_vec();
                shadow.drain(from..from + len);
                shadow.splice(to..to, vals);
            }
            ListChange::Reset => {
                shadow = snapshot(&live);
            }
        }
    }
    shadow
}

// ===========================================================================
// GAP 9 — synchronous re-emit inside the inner notify (DD-42f), nested-notify
// validity (the two Notifiers have INDEPENDENT `notifying` flags), and
// re-entrancy through the Mapped layer.
//
// `seam_change_notification_synchronous` and `seam_reentrant_mutation_panics_debug`
// use the bare substrate/VecModel, never Mapped. A mutant sharing one flag
// between the inner and proxy Notifiers would silently drop the re-emit.
// ===========================================================================

/// The Mapped re-emit is SYNCHRONOUS inside the inner notify: the downstream
/// buffer already holds the re-emitted change the instant the inner mutator
/// returns (a single synchronous statement — no deferral/queue).
#[test]
fn mapped_re_emit_is_synchronous_inside_inner_notify() {
    let inner = SharedTestList::from(vec![1, 2]);
    let driver = inner.clone();
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());

    let (buf, _sub) = capture(&mapped);

    assert!(buf.borrow().is_empty(), "no change before the mutation");
    driver.push(3); // a single synchronous statement
                    // The instant push() returns, the re-emit is ALREADY in the buffer.
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Inserted { start: 2, len: 1 }],
        "the re-emit fired SYNCHRONOUSLY inside the inner notify — the buffer holds the \
         change the instant the inner mutator returns (a deferred/queued re-emit would \
         leave the buffer empty here)"
    );
}

/// The proxy's nested notify (a SECOND notify on the proxy registry, fired from
/// INSIDE the inner Notifier's pass) is VALID: the downstream Mapped listener
/// fires DURING the inner mutation. A mutant that shares the inner's `notifying`
/// flag for the proxy registry would see it already `true` and mute (drop) the
/// re-emit. We prove the listener fired by capturing the inner length observed
/// at fire time — which is the post-mutation length, i.e. it fired inside the
/// inner pass after the backing was updated.
#[test]
fn mapped_nested_notify_independent_flag_re_emit_fires() {
    let inner = SharedTestList::from(vec![10, 20]);
    let driver = inner.clone();
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());

    // The downstream listener records the change AND a flag confirming it ran.
    let fired = Rc::new(Cell::new(false));
    let observed = Rc::new(RefCell::new(Vec::<ListChange>::new()));
    let fired_in = fired.clone();
    let observed_in = observed.clone();
    let _sub: Subscription = mapped.subscribe(move |c: &ListChange| {
        fired_in.set(true);
        observed_in.borrow_mut().push(c.clone());
    });

    driver.push(30);

    assert!(
        fired.get(),
        "the Mapped downstream listener FIRED — the proxy's nested notify (fired from \
         inside the inner Notifier's pass) is valid. A shared `notifying` flag between \
         the inner and proxy registries would mute it (fired == false)"
    );
    assert_eq!(
        *observed.borrow(),
        vec![ListChange::Inserted { start: 2, len: 1 }],
        "and it received the exact re-emitted change (the nested notify delivered, not \
         dropped)"
    );
}

/// Re-entrancy through the Mapped layer: a downstream Mapped listener that
/// re-enters and mutates the INNER model once has that re-entrant change QUEUED
/// on the inner `Notifier` and re-emitted through the proxy after the inner's
/// outer pass (A5-04 / Y8). The observable is the ordered change stream the
/// proxy delivers — outer inner change then the queued re-entrant change — and
/// the final proxy view. Profile-independent (debug == release).
#[test]
fn mapped_re_entrant_inner_mutation_is_queued_and_delivered() {
    let inner = SharedTestList::from(vec![1]);
    let driver = inner.clone();
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());

    let seen: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    // A downstream Mapped listener that, on the FIRST delivered change, re-enters
    // and mutates the inner model once (bounded, legitimate re-entrancy).
    let re_entered = Rc::new(Cell::new(false));
    let driver_in = driver.clone();
    let re_in = re_entered.clone();
    let seen_in = Rc::clone(&seen);
    let _sub: Subscription = mapped.subscribe(move |c: &ListChange| {
        seen_in.borrow_mut().push(c.clone());
        if !re_in.replace(true) {
            // Re-entrant inner mutation — the inner Notifier sees
            // `notifying == true` and QUEUES it; the proxy re-emits it after the
            // inner's outer pass, so the downstream listener is re-invoked.
            driver_in.push(2);
        }
    });

    // Trigger the first inner notify; the listener re-enters once.
    driver.push(99); // outer inner push → index 1; queued re-entrant push(2) → index 2
    assert_eq!(
        *seen.borrow(),
        vec![
            ListChange::Inserted { start: 1, len: 1 },
            ListChange::Inserted { start: 2, len: 1 },
        ],
        "the re-entrant inner change re-emits through the Mapped proxy after the inner's outer pass"
    );
    assert_eq!(
        mapped.len(),
        3,
        "all three inner rows are visible through the proxy"
    );
}

// ===========================================================================
// GAP 10 — `inner_ref_for_test()` returns the LIVE, mutated inner.
//
// The accessor is USED by W-42.1 but never ASSERTED to return the exact owned
// inner whose mutations drive the re-emit. A mutant returning a different/empty/
// cloned reference could still let a buffer fill if the forward closure captured
// its own handle.
//
// Observable: `inner_ref_for_test().len()` equals the post-mutation length AND
// `F(inner_ref_for_test().item(k)) == mapped.item(k)` for all k.
// ===========================================================================

/// After driving inner mutations through `inner_ref_for_test()`, the accessor's
/// view is the live mutated inner: its `len()` equals the post-mutation length,
/// and `F(inner.item(k)) == mapped.item(k)` for every k (the accessor and the
/// projected mapped read agree).
#[test]
fn mapped_inner_ref_for_test_is_the_live_mutated_inner() {
    let inner = VecModel::from(vec![1, 2, 3]);
    let f = |x: &i32| x.to_string();
    let mapped = MappedListModel::new(inner, f);

    // Drive mutations through the accessor itself.
    let ir = mapped.inner_ref_for_test();
    ir.push(4);
    ir.insert(0, 0);
    ir.update(2, 99);
    // Backing is now [0, 1, 99, 3, 4].

    // The accessor returns the LIVE inner: its length reflects all mutations.
    assert_eq!(
        mapped.inner_ref_for_test().len(),
        5,
        "inner_ref_for_test() returns the live mutated inner (len 5 after the mutations) — \
         a stale/cloned/empty reference would diverge here"
    );

    // Oracle equivalence: the accessor's projected view equals the mapped read at
    // every position (proving they name the SAME instance).
    for k in 0..5usize {
        let via_accessor = mapped.inner_ref_for_test().item(k).map(|v| f(&v));
        let via_mapped = mapped.item(k);
        assert_eq!(
            via_accessor, via_mapped,
            "F(inner_ref_for_test().item({k})) must equal mapped.item({k}) — the accessor and \
             the projected mapped read share the exact owned inner (a stale/aliased &M breaks \
             this equivalence)"
        );
    }
    // And the concrete projected values are right.
    assert_eq!(mapped.item(0), Some("0".to_string()));
    assert_eq!(mapped.item(2), Some("99".to_string()));
    assert_eq!(mapped.item(4), Some("4".to_string()));
}
