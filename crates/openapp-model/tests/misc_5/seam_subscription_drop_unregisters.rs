//! W-01.1 SEAM WITNESS — `Subscription` drop auto-unregisters the listener.
//! Card: p5m-01 (docs/build/phase5.0-Model/p5m-01-change-substrate.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5.
//!
//! Observable (band-aid-immune, AP#15): the **live `ListenerList` cardinality**
//! read through `ListSubstrate::listener_count()` (the `#[doc(hidden)]`
//! __test-support accessor; gate item 10 — not v0.1 public surface) AND a
//! captured `Arc<Cell<u32>>` spy the listener bumps. After `subscribe()` the
//! count is `baseline + 1`; after the `Subscription` is dropped it returns to
//! `baseline`; a post-drop mutation fires the spy **zero** times. Neither
//! observable is a return value / bool / proxy — they are the registry's real
//! cardinality and the spy's real fire-count.
//!
//! Wrong-fixes this catches:
//!   - a no-op `Subscription::drop` → count stays `baseline + 1` and the spy
//!     keeps firing after drop.
//!   - an unsubscribe that silences the wrong entry (e.g. a tombstone write
//!     landing on another entry's alive flag) → the dropped subscription's
//!     listener stays and a surviving one is lost.
//!
//! is_red = false — compile-then-behave (phase5.0-Async P5.0.2 precedent):
//! there is no `Subscription`/`ListenerList`/`subscribe` to read before this
//! card lands them, so before the card the assertions cannot even compile —
//! there is no RED runtime state to drive first. Authored at execution against
//! the real `subscribe`/`Subscription::drop` bodies this card lands.

use std::cell::Cell;
use std::rc::Rc;

use openapp_model::{ListChange, Notifier};

// The substrate is `!Send`/main-thread (the registry is `Rc<RefCell<…>>` +
// `Cell`), so the captured fire-count spy is an `Rc<Cell<u32>>` (the card's
// "captured `Arc<Cell<u32>>` spy" — `Rc` is the single-threaded analogue, same
// band-aid-immune observable: a real fire-count, not a bool).

#[test]
fn subscription_drop_returns_count_to_baseline_and_stops_spy() {
    let model = Notifier::<ListChange>::new();
    let baseline = model.listener_count();
    assert_eq!(baseline, 0, "fresh substrate has no listeners");

    // A captured spy the listener bumps on every delivered change.
    let spy = Rc::new(Cell::new(0u32));

    {
        let spy_in = spy.clone();
        let sub = model.subscribe(move |_change| {
            spy_in.set(spy_in.get() + 1);
        });

        // Live cardinality rose by exactly one.
        assert_eq!(
            model.listener_count(),
            baseline + 1,
            "subscribe() must register exactly one listener"
        );

        // A mutation while subscribed fires the spy.
        model.notify(&ListChange::Inserted { start: 0, len: 1 });
        assert_eq!(spy.get(), 1, "subscribed listener must receive the change");

        drop(sub);
    }

    // After drop, the LIVE registry count returned to baseline (the
    // tombstoned entry is excluded immediately, DD3).
    assert_eq!(
        model.listener_count(),
        baseline,
        "Subscription::drop must unregister the listener (count → baseline)"
    );

    // A post-drop mutation fires the spy ZERO further times.
    let before = spy.get();
    model.notify(&ListChange::Inserted { start: 5, len: 3 });
    model.notify(&ListChange::Inserted { start: 9, len: 2 });
    assert_eq!(
        spy.get(),
        before,
        "a dropped Subscription must receive no further changes"
    );
}

#[test]
fn id_keyed_removal_survives_a_vec_shift() {
    // Three subscriptions; drop the MIDDLE one. Id-keyed removal (DD3) must
    // remove exactly the middle listener and leave the other two intact —
    // an index-based removal that ran after a shift would drop the wrong one.
    let model = Notifier::<ListChange>::new();

    let a = Rc::new(Cell::new(0u32));
    let b = Rc::new(Cell::new(0u32));
    let c = Rc::new(Cell::new(0u32));

    let a_in = a.clone();
    let sub_a = model.subscribe(move |_| a_in.set(a_in.get() + 1));
    let b_in = b.clone();
    let sub_b = model.subscribe(move |_| b_in.set(b_in.get() + 1));
    let c_in = c.clone();
    let sub_c = model.subscribe(move |_| c_in.set(c_in.get() + 1));

    assert_eq!(model.listener_count(), 3);

    // Drop the middle subscription. Keep a and c registered.
    drop(sub_b);
    assert_eq!(model.listener_count(), 2, "exactly one listener removed");

    model.notify(&ListChange::Inserted { start: 0, len: 1 });
    assert_eq!(a.get(), 1, "first listener still fires");
    assert_eq!(b.get(), 0, "dropped middle listener must NOT fire");
    assert_eq!(
        c.get(),
        1,
        "third listener still fires (not removed by a shift)"
    );

    drop(sub_a);
    drop(sub_c);
    assert_eq!(model.listener_count(), 0, "all subscriptions dropped");
}
