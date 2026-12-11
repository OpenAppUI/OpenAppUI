//! Seam witnesses — mid-pass subscription lifecycle through the PUBLIC surface.
//!
//! The substrate's tombstone-unsubscribe design makes two listener-callback
//! patterns legal that the earlier `Weak`-back-pointer + id-keyed-`remove`
//! design turned into `RefCell` double-borrow panics (`notify` held the
//! registry `borrow_mut` across the whole pass; `Subscription::drop` and
//! `subscribe` both needed their own `borrow_mut`):
//!
//! 1. **Unsubscribe from inside a listener** (one-shot listeners, view
//!    teardown on `Reset`) — now a borrow-free `Cell` write, effective
//!    immediately (the alive check sits before every call, so an entry
//!    tombstoned earlier in the SAME pass never fires).
//! 2. **Subscribe from inside a listener** — appended past the pass's length
//!    snapshot, so the newcomer observes only events emitted after its
//!    `subscribe` returned.
//!
//! These witnesses drive both patterns end-to-end through `VecModel` (the
//! canonical public mutator → `notify` path) and a `FilteredListModel` proxy
//! (whose own outer registry is the same substrate), plus the live-count
//! observable through `ListSubstrate`. Every observable is a real fire-count
//! or live-listener cardinality — never a bare bool a band-aid could fake.

use openapp_model::ModelChannels;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_model::{FilteredListModel, ListChange, ListModel, Subscription, VecModel};
use openapp_signals::Signal;

/// One-shot listener through the fully public `VecModel` surface: the
/// listener drops its OWN `Subscription` from inside the callback fired by
/// `push`. Under the previous design this exact sequence panicked with a
/// `RefCell` double-borrow; now it must complete, fire exactly once, and stay
/// silent for every later mutation.
#[test]
fn vecmodel_listener_dropping_its_own_subscription_is_a_one_shot() {
    let model = VecModel::from(vec![1, 2, 3]);

    let fires = Rc::new(Cell::new(0usize));
    let self_slot: Rc<RefCell<Option<Subscription>>> = Rc::new(RefCell::new(None));

    let fires_in = Rc::clone(&fires);
    let slot_in = Rc::clone(&self_slot);
    let sub = model.subscribe(move |_c: &ListChange| {
        fires_in.set(fires_in.get() + 1);
        // Drop my own handle from INSIDE the pass — must not panic.
        *slot_in.borrow_mut() = None;
    });
    *self_slot.borrow_mut() = Some(sub);

    model.push(4); // fires the one-shot (and drops its Subscription mid-pass)
    assert_eq!(fires.get(), 1, "the one-shot fires for the first mutation");

    model.push(5);
    model.remove(0);
    model.update(0, 99);
    model.clear();
    assert_eq!(
        fires.get(),
        1,
        "after the self-drop, no later mutation reaches the listener"
    );
}

/// Cross-listener teardown through `VecModel`: the FIRST listener (a stand-in
/// for a controller reacting to a change) drops the SECOND listener's
/// `Subscription` mid-pass. The second listener must not fire even for the
/// in-flight event — the tombstone is observed by the alive check immediately
/// before its (skipped) call.
#[test]
fn vecmodel_listener_dropped_mid_pass_by_a_peer_never_fires() {
    let model = VecModel::<i32>::default();

    let victim_fires = Rc::new(Cell::new(0usize));
    let victim_slot: Rc<RefCell<Option<Subscription>>> = Rc::new(RefCell::new(None));

    // Registered FIRST → runs first → tombstones the victim mid-pass.
    let slot_in = Rc::clone(&victim_slot);
    let _dropper = model.subscribe(move |_c: &ListChange| {
        *slot_in.borrow_mut() = None;
    });

    let victim_fires_in = Rc::clone(&victim_fires);
    let victim_sub = model.subscribe(move |_c: &ListChange| {
        victim_fires_in.set(victim_fires_in.get() + 1);
    });
    *victim_slot.borrow_mut() = Some(victim_sub);

    model.push(7);
    assert_eq!(
        victim_fires.get(),
        0,
        "a listener tombstoned earlier in the SAME pass is skipped"
    );

    model.push(8);
    assert_eq!(victim_fires.get(), 0, "and stays silent on later mutations");
}

/// Mid-pass subscribe through `VecModel`: a listener registers a NEW listener
/// from inside its callback. The newcomer must not observe the in-flight
/// change (length snapshot) and must observe the next one — pinned via the
/// captured change payloads, not just counts.
#[test]
fn vecmodel_listener_subscribed_mid_pass_observes_only_later_changes() {
    let model = Rc::new(VecModel::<i32>::default());

    let newcomer_changes: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let newcomer_slot: Rc<RefCell<Option<Subscription>>> = Rc::new(RefCell::new(None));

    // `Weak`, not `Rc`: the recruiter closure is stored in the model's own
    // registry, so a strong capture would be an Rc cycle (model → registry →
    // closure → model) and a Miri-visible leak.
    let model_weak = Rc::downgrade(&model);
    let changes_in = Rc::clone(&newcomer_changes);
    let slot_in = Rc::clone(&newcomer_slot);
    let _recruiter = model.subscribe(move |_c: &ListChange| {
        // Subscribe once, from INSIDE the first pass — must not panic.
        if slot_in.borrow().is_none() {
            let model_in = model_weak
                .upgrade()
                .expect("the model is alive for the whole test");
            let captured = Rc::clone(&changes_in);
            let sub = model_in.subscribe(move |c: &ListChange| {
                captured.borrow_mut().push(c.clone());
            });
            *slot_in.borrow_mut() = Some(sub);
        }
    });

    model.push(10); // in-flight event: recruiter subscribes the newcomer
    assert!(
        newcomer_changes.borrow().is_empty(),
        "the mid-pass subscriber must NOT receive the in-flight change"
    );

    model.push(20); // the newcomer's first observed event
    assert_eq!(
        *newcomer_changes.borrow(),
        vec![ListChange::Inserted { start: 1, len: 1 }],
        "the mid-pass subscriber receives exactly the NEXT change onward"
    );
}

/// The same one-shot pattern through a PROXY's outer registry: a subscriber on
/// a signal-bound `FilteredListModel` drops its own `Subscription` from inside
/// the outer `Reset` that `flip_predicate` emits. The proxy's outer notify
/// pass is the same substrate, so the tombstone must be just as legal there.
#[test]
fn filtered_proxy_outer_listener_self_drop_is_a_one_shot() {
    type Pred = fn(&i32) -> bool;
    let gt5: Pred = |x: &i32| *x > 5;
    let signal: Signal<Pred> = Signal::new(gt5);
    let proxy = FilteredListModel::with_signal_predicate(VecModel::from(vec![1, 6, 7, 8]), signal);
    assert_eq!(proxy.len(), 3, "initial kept view: 6, 7, 8");

    let fires = Rc::new(Cell::new(0usize));
    let self_slot: Rc<RefCell<Option<Subscription>>> = Rc::new(RefCell::new(None));

    let fires_in = Rc::clone(&fires);
    let slot_in = Rc::clone(&self_slot);
    let sub = proxy.subscribe(move |_c: &ListChange| {
        fires_in.set(fires_in.get() + 1);
        *slot_in.borrow_mut() = None;
    });
    *self_slot.borrow_mut() = Some(sub);

    // Each flip drives one outer `Reset` through the proxy's own registry.
    proxy.refilter(); // outer Reset #1: the one-shot fires + self-drops
    proxy.refilter(); // outer Reset #2: nobody live to receive it
    assert_eq!(
        fires.get(),
        1,
        "the outer one-shot fires once; the second translated change is silenced"
    );
    // The proxy view itself stayed correct throughout.
    assert_eq!(proxy.len(), 3);
}

/// Live-count immediacy through `ListSubstrate` (the doc-hidden seam driver):
/// `listener_count` is the LIVE cardinality — a `Subscription` dropped from
/// inside a pass leaves the count the instant the tombstone is written,
/// independent of when the registry physically compacts the entry.
#[test]
fn listener_count_reflects_mid_pass_tombstones_immediately() {
    let notifier = openapp_model::Notifier::<openapp_model::ListChange>::new();

    let self_slot: Rc<RefCell<Option<Subscription>>> = Rc::new(RefCell::new(None));
    let slot_in = Rc::clone(&self_slot);
    let sub = notifier.subscribe(move |_c: &ListChange| {
        *slot_in.borrow_mut() = None;
    });
    *self_slot.borrow_mut() = Some(sub);

    let _stayer = notifier.subscribe(|_c: &ListChange| {});
    assert_eq!(notifier.listener_count(), 2);

    notifier.notify(&ListChange::Inserted { start: 0, len: 1 }); // the first listener self-drops mid-pass
    assert_eq!(
        notifier.listener_count(),
        1,
        "the live count excludes the tombstoned entry immediately"
    );

    // 10 further emits: the survivor keeps receiving, the count is stable.
    for _ in 0..10 {
        notifier.notify(&ListChange::Inserted { start: 0, len: 1 });
    }
    assert_eq!(notifier.listener_count(), 1);
}
