//! WITNESS — `Event<T>` graph participation + identity (contract 5).
//!
//! * Each event owns exactly ONE backing graph node: `signal_count` rises by 1
//!   per `Event::new` and falls back when the event (and its subscribers) are
//!   dropped and the graveyard drains.
//! * [`Event::id`] is a stable [`SignalId`] — equal across clones of the same
//!   event, distinct across separate events.

use openapp_signals::{Event, SignalRuntime, SignalScope};

use crate::common::on_main;

#[test]
fn each_event_owns_one_backing_node_and_reclaims_it_on_drop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            SignalRuntime::flush();
            SignalRuntime::drain_graveyard();
            let base = SignalRuntime::signal_count();

            let ev = Event::<i32>::new();
            assert_eq!(
                SignalRuntime::signal_count(),
                base + 1,
                "an event adds exactly one backing signal node"
            );

            // Subscribers do NOT add signal nodes (they are effects).
            let s1 = ev.subscribe(|_: &i32| {});
            let s2 = ev.subscribe(|_: &i32| {});
            assert_eq!(SignalRuntime::signal_count(), base + 1);

            drop((s1, s2, ev));
            SignalRuntime::flush();
            SignalRuntime::drain_graveyard();
            assert_eq!(
                SignalRuntime::signal_count(),
                base,
                "dropping the event + its subs reclaims the backing node"
            );
        });
    });
}

#[test]
fn id_is_stable_across_clones_and_distinct_across_events() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Event::<i32>::new();
            let a2 = a.clone();
            let b = Event::<i32>::new();

            assert_eq!(a.id(), a2.id(), "a clone shares the same backing identity");
            assert_ne!(a.id(), b.id(), "separate events have separate identities");

            // The id is an opaque, stable u64 join key (mirrors Signal::id).
            assert_eq!(a.id().as_u64(), a2.id().as_u64());
            assert_ne!(a.id().as_u64(), b.id().as_u64());
        });
    });
}
