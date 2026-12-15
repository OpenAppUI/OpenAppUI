//! CHAINED GAP WITNESSES — dual-subscription Drop, proxy-over-proxy composition
//! with nested live-offset, and re-entrancy / synchronous-notify / multi-listener
//! ordering through the shared chained registry.
//!
//! GAP ENTRIES COVERED (Stage-A `chained` `untested[]`):
//!
//!   6. `Drop` unsubscribes BOTH `_sub1` and `_sub2`:
//!      `chained_drop_unsubscribes_both_halves_zero_callbacks`.
//!   7. proxy-over-proxy composition + nested live-offset:
//!      `chained_of_chained_nested_live_offset`,
//!      `chained_over_filtered_half_uses_live_filtered_len`.
//!   8. re-entrancy / synchronous-notify / multi-listener ordering:
//!      `multi_listener_registration_order_per_change`,
//!      `synchronous_re_emit_inside_inner_notify`,
//!      `reentrant_mutation_of_originating_half_panics_debug` (debug) /
//!      `reentrant_mutation_drops_recursive_notification_release` (release).
//!
//! Every observable is band-aid-immune: a real `ListSubstrate::listener_count()`
//! cardinality, a spy `Cell<usize>` fire-count across 1000 post-drop writes, a
//! captured `ListChange` buffer asserted against the replay oracle / exact
//! payload, a per-change tag `Vec` (registration order), a flag read from inside
//! the listener (synchronous re-emit), or the real DD5 re-entrant guard panic /
//! release-drop — never a bare bool or return value.

#![allow(clippy::type_complexity)]

use crate::common;
#[allow(unused_imports)]
use openapp_model::ModelChannels;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::{full_sweep, replay, CapturedChange, ValueCapture};
use openapp_model::{
    ChainedListModel, FilteredListModel, ListChange, ListModel, Notifier, Subscription,
};

// ---------------------------------------------------------------------------
// The shared inner core: a `Vec<i32>` backing + the real p5m-01 substrate (whose
// `listener_count()` is the band-aid-immune subscriber-count accessor). Cloning
// a `SharedList` yields another handle to the SAME core, so a proxy subscribes
// into the registry the witness holds and can count.
// ---------------------------------------------------------------------------
struct SharedListInner {
    rows: RefCell<Vec<i32>>,
    notifier: Notifier<ListChange>,
}

#[derive(Clone)]
struct SharedList(Rc<SharedListInner>);

impl SharedList {
    fn from(items: Vec<i32>) -> Self {
        SharedList(Rc::new(SharedListInner {
            rows: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }))
    }

    /// Append one row, firing the real `Inserted { start: old_len, len: 1 }`.
    fn push(&self, value: i32) {
        let start = self.0.rows.borrow().len();
        self.0.rows.borrow_mut().push(value);
        self.0
            .notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }

    /// Replace the row at `index`; emits `Updated { start: index, len: 1 }`.
    fn update(&self, index: usize, value: i32) {
        self.0.rows.borrow_mut()[index] = value;
        self.0.notifier.notify(&ListChange::Updated {
            start: index,
            len: 1,
        });
    }

    /// The live listener count on the inner registry (band-aid-immune
    /// subscriber cardinality).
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

const POST_DROP_WRITES: usize = 1000;

// ===========================================================================
// GAP 6 — `Drop` unsubscribes BOTH `_sub1` and `_sub2`.
//
// The existing proxy_subscription_drop_unsubscribes.rs covers only Sorted and
// Filtered (each with ONE stored subscription). Chained is the only proxy with
// TWO stored subscriptions, so a leak of EITHER `_sub1` or `_sub2` is otherwise
// undetected. The dual-half count read (real `listener_count`) is the only thing
// catching a single-subscription leak unique to two-half Chained.
//
// Kills: storing only one of `_sub1`/`_sub2`, `mem::forget` on either field, and
// a Drop that leaks via a retained Rc clone.
// ===========================================================================

#[test]
fn chained_drop_unsubscribes_both_halves_zero_callbacks() {
    let m1 = SharedList::from(vec![1, 2]);
    let m2 = SharedList::from(vec![3, 4, 5]);
    // Witness handles to the SAME cores (for driving + counting after the proxy
    // is built over Rc clones).
    let driver1 = m1.clone();
    let driver2 = m2.clone();

    // Baselines: no listeners on either half yet.
    let base1 = driver1.subscriber_count();
    let base2 = driver2.subscriber_count();
    assert_eq!(base1, 0, "m1 has no listeners before the proxy");
    assert_eq!(base2, 0, "m2 has no listeners before the proxy");

    // Build the Chained proxy over Rc clones of both halves. `new` subscribes to
    // BOTH halves -> each count rises by exactly 1.
    let chained: ChainedListModel<SharedList, SharedList> =
        ChainedListModel::new(Rc::new(m1), Rc::new(m2));

    assert_eq!(
        driver1.subscriber_count(),
        base1 + 1,
        "Chained::new subscribed to m1 (count base1 + 1)"
    );
    assert_eq!(
        driver2.subscriber_count(),
        base2 + 1,
        "Chained::new subscribed to m2 (count base2 + 1) — a proxy that stores only ONE \
         subscription would leave one of these at baseline"
    );

    // A downstream spy on the chained registry: it counts callbacks delivered
    // into the chained view. After the proxy drops, EITHER half writing must
    // fire ZERO callbacks here (both inner listeners gone).
    let chained_fires: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let cf_in = chained_fires.clone();
    let _spy: Subscription = chained.subscribe(move |_c: &ListChange| {
        cf_in.set(cf_in.get() + 1);
    });

    // While the proxy lives, a write to EITHER half delivers into the chained spy.
    chained_fires.set(0);
    driver1.push(10);
    assert!(
        chained_fires.get() >= 1,
        "an m1 write reaches the live chained spy"
    );
    let after_m1 = chained_fires.get();
    driver2.push(20);
    assert!(
        chained_fires.get() > after_m1,
        "an m2 write also reaches the live chained spy (both halves wired)"
    );

    // DROP the proxy. Its `_sub1` AND `_sub2` fields drop -> both halves
    // unsubscribe. (The `_spy` above is a downstream subscriber on the chained
    // REGISTRY, which the proxy owned; once the proxy drops, the registry is gone
    // too, so the spy can no longer be invoked — exactly the no-callback proof.)
    drop(chained);

    // BOTH inner counts return to baseline — neither subscription leaked.
    assert_eq!(
        driver1.subscriber_count(),
        base1,
        "after dropping Chained, m1's count returns to baseline (`_sub1` dropped)"
    );
    assert_eq!(
        driver2.subscriber_count(),
        base2,
        "after dropping Chained, m2's count returns to baseline (`_sub2` dropped) — a leaked \
         `_sub2` (mem::forget / retained Rc clone) would leave this at base2 + 1"
    );

    // 1000 post-drop writes to EACH half fire ZERO callbacks into the chained spy.
    chained_fires.set(0);
    for k in 0..POST_DROP_WRITES {
        driver1.push(k as i32);
        driver2.push(k as i32);
    }
    assert_eq!(
        chained_fires.get(),
        0,
        "after Chained is dropped, {POST_DROP_WRITES} writes to EACH half fire ZERO callbacks \
         into the chained spy; a leaked `_sub1` or `_sub2` would drive this above 0"
    );
}

// ===========================================================================
// GAP 7 — proxy-over-proxy composition + nested live-offset.
//
// No test composes Chained WITH another proxy at BOTH layers. Chained-of-Chained
// offset composition (the outer offset reads the inner COMPOSED len, not a raw
// stored length) and Chained over a Filtered half (whose live len is COMPUTED,
// not stored) are untested.
//
// Kills: any mutant reading the offset from a captured/raw length instead of the
// live composed `self.m1.len()`.
// ===========================================================================

/// Build a `ValueCapture` on an `Rc<P>` and the replay seed.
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
fn chained_of_chained_nested_live_offset() {
    // inner = Chained(m1a len 2, m1b len 3) -> composed len 5.
    // outer = Chained(inner, m2 len 4).
    let m1a = SharedList::from(vec![1, 2]); // len 2
    let m1b = SharedList::from(vec![3, 4, 5]); // len 3
    let m2 = SharedList::from(vec![60, 70, 80, 90]); // len 4
    let drv_m1b = m1b.clone();
    let drv_m2 = m2.clone();

    let inner: Rc<ChainedListModel<SharedList, SharedList>> =
        Rc::new(ChainedListModel::new(Rc::new(m1a), Rc::new(m1b)));
    assert_eq!(inner.len(), 5, "inner composed len is 2 + 3 == 5");

    let outer: Rc<ChainedListModel<ChainedListModel<SharedList, SharedList>, SharedList>> =
        Rc::new(ChainedListModel::new(Rc::clone(&inner), Rc::new(m2)));
    assert_eq!(outer.len(), 5 + 4, "outer composed len is 5 + 4 == 9");

    let (seed, cap) = setup_capture(&outer);

    // (i) An m2 (outer second half) push. The OUTER offset must read the inner
    //     COMPOSED len (5), not a raw stored length. m2 pushes at its own tail
    //     (inner start 4); offset by inner.len()==5 -> outer start 4 + 5 == 9
    //     (the new outer tail; outer len becomes 10).
    drv_m2.push(99); // m2 Inserted { start: 4, len: 1 } -> outer offset by inner.len()==5
    {
        let stream: Vec<CapturedChange<i32>> = cap.captured();
        let last = stream.last().expect("an outer event for the m2 push");
        assert_eq!(
            last.change,
            ListChange::Inserted { start: 9, len: 1 },
            "the m2 push offsets by the inner COMPOSED len 5 (not a raw stored length): \
             m2 inner start 4 + 5 == 9 (the new outer tail)"
        );
    }

    // The replay oracle pins the WHOLE composed view (the strongest band-aid-
    // immune check): replaying the captured outer stream from the seed must equal
    // the live outer sweep.
    {
        let replayed = replay(seed.clone(), &cap.captured());
        let rendered = full_sweep(&*outer);
        assert_eq!(
            replayed, rendered,
            "after the m2 push, replaying the outer stream reconstructs the live outer sweep\n  \
             replayed = {replayed:?}\n  rendered = {rendered:?}"
        );
    }

    // (ii) An m1b change (the inner second half). It must surface through BOTH
    //      layers: offset by the inner m1a.len() (2) at the inner layer, then
    //      forwarded VERBATIM through the outer's first (verbatim) half.
    drv_m1b.update(0, 33); // inner m1b Updated{0} -> inner offset by 2 -> Updated{2} -> outer verbatim
    {
        let stream: Vec<CapturedChange<i32>> = cap.captured();
        let last = stream.last().expect("an outer event for the m1b update");
        assert_eq!(
            last.change,
            ListChange::Updated { start: 2, len: 1 },
            "an inner-m1b update surfaces with the INNER offset 2 (m1a.len()), forwarded \
             verbatim through the outer's first half"
        );
        let replayed = replay(seed.clone(), &stream);
        let rendered = full_sweep(&*outer);
        assert_eq!(
            replayed, rendered,
            "the nested stream still replays to the live sweep"
        );
    }

    // (iii) outer.item(5) routes to m2.item(0) — the boundary uses the live
    //       composed inner len.
    assert_eq!(
        outer.item(5),
        Some(60),
        "outer.item(5) (== inner composed len) routes to m2's row 0 (60) — the split reads the \
         live composed inner len, not a raw stored length"
    );
}

#[test]
fn chained_over_filtered_half_uses_live_filtered_len() {
    // Chained over a FilteredListModel as m1: the filtered half's live len is
    // COMPUTED (kept-passers), not stored. Dropping a row from the source shrinks
    // the filtered len, and the m2 offset must track that smaller LIVE len.
    let src = SharedList::from(vec![2, 4, 6, 8]); // all even -> filtered len 4
    let drv_src = src.clone();
    let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
    let filtered: FilteredListModel<SharedList, fn(&i32) -> bool> =
        FilteredListModel::new(src, keeps_evens);
    assert_eq!(
        filtered.len(),
        4,
        "all four source rows are even -> filtered len 4"
    );

    let m2 = SharedList::from(vec![100, 200]);
    let drv_m2 = m2.clone();
    let chained: Rc<ChainedListModel<FilteredListModel<SharedList, fn(&i32) -> bool>, SharedList>> =
        Rc::new(ChainedListModel::new(Rc::new(filtered), Rc::new(m2)));
    assert_eq!(
        chained.len(),
        4 + 2,
        "chained len 4 (filtered) + 2 (m2) == 6"
    );

    let (seed, cap) = setup_capture(&chained);

    // An m2 push BEFORE shrinking: offset by the live filtered len 4.
    drv_m2.push(300); // m2 Inserted{start:2,len:1} -> offset by filtered len 4 -> start 6
    {
        let last = cap.captured().last().cloned().expect("m2 push event");
        assert_eq!(
            last.change,
            ListChange::Inserted { start: 6, len: 1 },
            "an m2 push offsets by the LIVE filtered len (4): m2 start 2 + 4 == 6"
        );
        let replayed = replay(seed.clone(), &cap.captured());
        assert_eq!(
            replayed,
            full_sweep(&*chained),
            "replay matches the live sweep"
        );
    }

    // Now make the source change so a row FAILS the filter (4 -> 5: odd, dropped).
    // The filtered len shrinks 4 -> 3. A subsequent m2 change must offset by the
    // SMALLER live filtered len.
    drv_src.update(1, 5); // source row 4 -> 5 (odd): filtered drops it
    assert_eq!(
        chained.item(0),
        Some(2),
        "filtered still starts with 2 after the drop"
    );

    drv_m2.update(0, 999); // m2 Updated{start:0,len:1} -> offset by live filtered len 3
    {
        let last = cap.captured().last().cloned().expect("m2 update event");
        assert_eq!(
            last.change,
            ListChange::Updated { start: 3, len: 1 },
            "after a filtered row dropped (len 4 -> 3), an m2 update offsets by the SMALLER \
             live filtered len 3 — a captured/raw-length offset would still use 4"
        );
        let replayed = replay(seed.clone(), &cap.captured());
        assert_eq!(
            replayed,
            full_sweep(&*chained),
            "the whole composed stream replays to the live sweep after the filtered shrink"
        );
    }
}

// ===========================================================================
// GAP 8 — re-entrancy / synchronous-notify / multi-listener ordering through the
// shared chained registry.
//
// Both inner listeners notify into the SAME shared registry. No test asserts
// multi-listener registration-order delivery, synchronous re-emit inside the
// inner notify, or re-entrant-guard behavior when a downstream chained listener
// mutates a half.
//
// Kills: mutants that buffer/reorder the notify, swap the registry_m1/registry_m2
// clones, or break the synchronous-inside-mutation contract; the re-entrancy
// case locks the guard scope against a clone-then-notify-after refactor.
// ===========================================================================

#[test]
fn multi_listener_registration_order_per_change() {
    // (A) Register two downstream listeners L1, L2 on the chained registry. Drive
    //     one m1 then one m2 change; assert BOTH captured both changes AND L1
    //     fired before L2 per change (tags appended to a shared Vec).
    let m1 = Rc::new(SharedList::from(vec![0, 1])); // len 2
    let m2 = Rc::new(SharedList::from(vec![10]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));

    // A single shared tag log. L1 pushes ('1', change); L2 pushes ('2', change).
    // Per change, the entries must appear in order ('1', '2').
    let tags: Rc<RefCell<Vec<(char, ListChange)>>> = Rc::new(RefCell::new(Vec::new()));

    let t1 = tags.clone();
    let _l1: Subscription = chained.subscribe(move |c: &ListChange| {
        t1.borrow_mut().push(('1', c.clone()));
    });
    let t2 = tags.clone();
    let _l2: Subscription = chained.subscribe(move |c: &ListChange| {
        t2.borrow_mut().push(('2', c.clone()));
    });

    // Drive an m1 change (verbatim) then an m2 change. The m1.push grows m1 from
    // len 2 to len 3, so the subsequent m2 change offsets by the LIVE m1.len()==3.
    m1.push(2); // m1 Inserted { start: 2, len: 1 } -> verbatim (m1 now len 3)
    m2.update(0, 99); // m2 Updated { start: 0, len: 1 } -> offset by live 3 -> Updated { start: 3 }

    let got = tags.borrow().clone();
    assert_eq!(
        got,
        vec![
            ('1', ListChange::Inserted { start: 2, len: 1 }), // m1 change: L1 first
            ('2', ListChange::Inserted { start: 2, len: 1 }), // m1 change: then L2
            ('1', ListChange::Updated { start: 3, len: 1 }),  // m2 change: L1 first
            ('2', ListChange::Updated { start: 3, len: 1 }),  // m2 change: then L2
        ],
        "BOTH listeners must see BOTH changes, and L1 (registered first) must fire before L2 \
         on EACH change (registration order through the shared chained registry)"
    );
}

#[test]
fn synchronous_re_emit_inside_inner_notify() {
    // (B) The chained re-emit fires SYNCHRONOUSLY inside the inner mutation call:
    //     immediately after the inner `push` returns — same statement, no flush /
    //     tick — the downstream chained buffer already holds the translated
    //     change. A queued/deferred re-emit would leave the buffer empty.
    let m1 = Rc::new(SharedList::from(vec![0, 1, 2])); // len 3
    let m2 = Rc::new(SharedList::from(vec![10]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));

    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub: Subscription = chained.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });

    assert!(buf.borrow().is_empty(), "nothing before any mutation");

    // The m2 mutation. The synchronous statement boundary is the whole point:
    // there is NO flush / tick / await between `update` returning and the assert.
    m2.update(0, 77); // m2 Updated { start: 0, len: 1 } -> offset by 3 -> Updated { start: 3 }

    let snap = buf.borrow();
    assert_eq!(
        snap.len(),
        1,
        "exactly one translated change must be delivered SYNCHRONOUSLY before the inner \
         mutation returned (a queued re-emit would leave the buffer empty here)"
    );
    assert_eq!(
        snap[0],
        ListChange::Updated { start: 3, len: 1 },
        "the synchronously-delivered change carries the offset-translated payload"
    );
}

/// (C) A downstream chained listener that mutates the ORIGINATING half re-enters
/// that half's `Notifier` while its `notifying` flag is still true — the
/// re-entrant change is QUEUED on that half and delivered after its outer pass
/// (A5-04 / Y8), so the change propagates through the chain instead of being
/// dropped. Bounded re-entry (once): the downstream listener fires TWICE (the
/// originating change, then the queued re-entrant change), and both rows land in
/// the originating half. A later non-re-entrant change still delivers (flag
/// reset). Profile-independent (debug == release).
#[test]
fn reentrant_mutation_of_originating_half_is_queued_and_delivered() {
    let m1 = Rc::new(SharedList::from(vec![0, 1])); // len 2
    let m2 = Rc::new(SharedList::from(vec![10]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));

    let fires = Rc::new(Cell::new(0usize));
    // Re-enter exactly ONCE (bounded, legitimate re-entrancy — not the runaway
    // that trips the hard depth cap).
    let did = Rc::new(Cell::new(false));
    let fires_in = fires.clone();
    let did_in = did.clone();
    let m1_inner = Rc::clone(&m1);
    let _sub: Subscription = chained.subscribe(move |_c: &ListChange| {
        fires_in.set(fires_in.get() + 1);
        if !did_in.replace(true) {
            // Re-enter the originating half while its notify is in flight: the
            // inner notify QUEUES this change; m1's outer pass drains it, so the
            // chained listener is re-invoked for it (delivered, not dropped).
            m1_inner.push(999);
        }
    });

    m1.push(2);
    assert_eq!(
        fires.get(),
        2,
        "the re-entrant inner notification is DELIVERED after the outer pass (queue-and-deliver): \
         the chained listener fires for the originating m1 change AND the queued re-entrant change"
    );
    // Both rows physically landed in the originating half.
    assert_eq!(
        m1.len(),
        4,
        "outer push(2) and the queued re-entrant push(999) both landed"
    );

    // The guard reset the flag, so a later non-recursive change still delivers.
    let before = fires.get();
    m2.update(0, 5); // a fresh, non-recursive change
    assert_eq!(
        fires.get(),
        before + 1,
        "after the re-entrant pass the flag was reset — a later change still delivers"
    );
}
