//! `Event::listen` is the one-call form of the common case: the listener lives
//! exactly as long as the scope it is made in — delivered while the scope
//! lives, gone when it drops — with no guard to keep and no `.persist()`.
use crate::common::on_main;
use openapp_signals::{Event, SignalRuntime as Rt, SignalScope};
use std::{cell::Cell, rc::Rc};

#[test]
fn a_listener_lives_exactly_as_long_as_its_scope() {
    on_main(|| {
        let ev = Event::<u32>::new();
        let seen = Rc::new(Cell::new(0));
        let scope = SignalScope::new();
        scope.run(|| {
            let seen = seen.clone();
            ev.listen(move |n| seen.set(seen.get() + n));
        });
        assert_eq!(
            ev.subscriber_count(),
            1,
            "nothing to keep: the scope holds it"
        );
        ev.fire(2);
        Rt::flush();
        assert_eq!(seen.get(), 2, "delivered while the scope lives");
        drop(scope);
        Rt::flush();
        assert_eq!(ev.subscriber_count(), 0, "gone with its scope");
        ev.fire(5);
        Rt::flush();
        assert_eq!(seen.get(), 2, "no delivery after the scope dropped");
    });
}

/// The guarded form still ends early when its guard drops.
#[test]
fn subscribe_remains_the_guarded_form() {
    on_main(|| {
        let ev = Event::<()>::new();
        let scope = SignalScope::new();
        let guard = scope.run(|| ev.subscribe(|_| {}));
        assert_eq!(ev.subscriber_count(), 1);
        drop(guard);
        Rt::flush();
        assert_eq!(
            ev.subscriber_count(),
            0,
            "the guard ends it before the scope"
        );
        drop(scope);
    });
}
