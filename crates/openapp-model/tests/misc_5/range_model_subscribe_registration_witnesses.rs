//! GAP — `RangeModel::subscribe` (`range_model.rs:203-205`) is under-pinned: the
//! existing W-32.1 witness checks only a SINGLE subscriber's fire-count (stays 0)
//! and a clean drop. It does NOT pin that `subscribe` actually **registers** the
//! listener into the real registry, that multiple subscribes mint DISTINCT
//! droppable handles, or that dropping the model BEFORE the subscription
//! is a clean no-op (the handle's borrow-free tombstone write has no
//! surviving registry to observe it).
//!
//! ## Why the fire-count alone is insufficient
//!
//! A `RangeModel` is immutable and never `notify`s, so the fire-count is `0`
//! whether `subscribe` registers a real listener OR hands back a `Subscription`
//! over an empty / unrelated registry (a no-op stub). The fire-count observable
//! cannot distinguish the two — the DD-2 "genuine droppable Subscription, not a
//! stub" claim is therefore under-pinned.
//!
//! ## Band-aid-immune observables
//!
//! 1. **Registration cardinality.** `RangeModel::listener_count()` (the
//!    `#[doc(hidden)]` __test-support accessor mirroring
//!    `ListSubstrate::listener_count`) reads the REAL `Notifier` registry. The
//!    witness pins `0 -> 1 -> 2 -> 1 -> 0` across subscribe/drop — the only
//!    band-aid-immune proof that `subscribe` registers into the production
//!    registry rather than a stub. A stub that drops the listener leaves the
//!    count at 0 and is caught.
//! 2. **Distinct droppable handles.** Two subscribes are held simultaneously
//!    (count == 2) and dropped one at a time (count 2 -> 1 -> 0), proving each
//!    mints its own independent registry entry.
//! 3. **Drop-model-before-subscription no-op.** Holding a `Subscription`
//!    past the model's drop and then dropping the handle must be a clean
//!    no-op — the handle owns only the jointly-owned alive flag, so the
//!    tombstone write (`alive.set(false)`) touches no freed registry and
//!    cannot panic.

use openapp_model::ModelChannels;
use openapp_model::ModelPublisher;
use std::cell::Cell;
use std::rc::Rc;

use openapp_model::RangeModel;

#[test]
fn subscribe_registers_into_the_real_registry_count_zero_one_two_one_zero() {
    // The registration observable: a fresh model has ZERO listeners; each
    // subscribe adds exactly one to the REAL registry; each drop removes exactly
    // one. A `subscribe` stub that drops the listener (returns a Subscription over
    // an empty/unrelated registry) leaves the count at 0 and is caught — the
    // fire-count observable cannot distinguish that, this can.
    let m = RangeModel::new(0..3);

    assert_eq!(
        m.notifier().listener_count(),
        0,
        "a fresh RangeModel has no registered listeners"
    );

    let s1 = m.subscribe(|_change| {});
    assert_eq!(
        m.notifier().listener_count(),
        1,
        "subscribe must REGISTER the listener — count 0 -> 1 (kills a stub that \
         drops the listener / subscribes into an empty registry)"
    );

    let s2 = m.subscribe(|_change| {});
    assert_eq!(
        m.notifier().listener_count(),
        2,
        "a second subscribe mints a DISTINCT entry — count 1 -> 2"
    );

    // Dropping handles removes entries one at a time (RAII unregister, DD3).
    drop(s1);
    assert_eq!(
        m.notifier().listener_count(),
        1,
        "dropping the first subscription removes exactly one entry — count 2 -> 1"
    );

    drop(s2);
    assert_eq!(
        m.notifier().listener_count(),
        0,
        "dropping the second subscription returns to 0 — count 1 -> 0"
    );
}

#[test]
fn distinct_subscriptions_unregister_independently_regardless_of_drop_order() {
    // Three concurrent subscriptions; drop them in a non-sequential order and pin
    // the count after each, proving each handle owns its own registry entry and
    // unregisters exactly that one (not the most-recent, not all).
    let m = RangeModel::new(10..14);
    assert_eq!(m.notifier().listener_count(), 0);

    let a = m.subscribe(|_| {});
    let b = m.subscribe(|_| {});
    let c = m.subscribe(|_| {});
    assert_eq!(
        m.notifier().listener_count(),
        3,
        "three subscribes -> 3 registered listeners"
    );

    // Drop the MIDDLE one first.
    drop(b);
    assert_eq!(
        m.notifier().listener_count(),
        2,
        "dropping the middle subscription leaves exactly two"
    );

    // Then the FIRST.
    drop(a);
    assert_eq!(
        m.notifier().listener_count(),
        1,
        "dropping the first subscription leaves exactly one"
    );

    // Then the LAST.
    drop(c);
    assert_eq!(
        m.notifier().listener_count(),
        0,
        "dropping the last subscription returns the registry to empty"
    );
}

#[test]
fn dropping_the_model_before_the_subscription_is_a_clean_no_op() {
    // Post-model-drop handle drop: when the model is dropped FIRST, the
    // subscription still owns the jointly-owned alive flag, and its `Drop`
    // is a borrow-free tombstone write (`alive.set(false)`) — a clean no-op
    // with no registry left to observe it (and nothing to panic on).
    //
    // A fire counter (always 0) confirms the listener is genuine but is incidental
    // here; the load-bearing observable is "no panic when the handle outlives the
    // model".
    let fired = Rc::new(Cell::new(0usize));
    let fired_in = fired.clone();

    let m = RangeModel::new(0..5);
    let sub = m.subscribe(move |_change| {
        fired_in.set(fired_in.get() + 1);
    });
    assert_eq!(
        m.notifier().listener_count(),
        1,
        "the listener is registered while the model lives"
    );

    // Drop the MODEL first — its registry (held behind the `Notifier`'s `Rc`)
    // is freed; only the subscription's co-owned alive flag survives.
    drop(m);

    // Now drop the subscription. This MUST NOT panic: the tombstone write is
    // borrow-free and the freed registry is never touched.
    drop(sub);

    // The listener never fired (no mutator ever existed, and dropping cannot
    // notify).
    assert_eq!(
        fired.get(),
        0,
        "an immutable RangeModel never fires its listener, even across drop-ordering"
    );
}

#[test]
fn multiple_subscriptions_all_survive_model_drop_without_panic() {
    // The multi-subscriber variant of the Weak no-op: hold SEVERAL subscriptions,
    // drop the model, then drop each handle. Every drop must independently no-op
    // (each `Weak` fails to upgrade) — pinning that the freed-registry path is not
    // order- or count-sensitive.
    let m = RangeModel::new(100..110);
    let s1 = m.subscribe(|_| {});
    let s2 = m.subscribe(|_| {});
    let s3 = m.subscribe(|_| {});
    assert_eq!(
        m.notifier().listener_count(),
        3,
        "three live registrations before model drop"
    );

    // Model gone first.
    drop(m);

    // Each handle drops cleanly against the freed registry, in an arbitrary order.
    // Reaching the end of the test without a panic IS the assertion (the `Weak`
    // no-op held for all three): a use-after-free in `unregister` would abort here.
    drop(s2);
    drop(s1);
    drop(s3);
}
