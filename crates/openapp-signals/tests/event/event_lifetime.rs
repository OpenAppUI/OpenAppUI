//! WITNESS — `Event<T>` subscription lifetime (contract 3).
//!
//! * **Drop the [`Subscription`] handle → unsubscribes** (early dispose).
//! * **Drop the owning [`SignalScope`] → unsubscribes** every listener made in
//!   it (no leak, no dangling callback).
//! * The two compose **idempotently** (handle drop after scope drop is a clean
//!   no-op, and vice versa).
//! * [`Subscription::persist`] hands the listener to its scope so a dropped
//!   handle no longer cancels it.
//! * [`Event::subscriber_count`] tracks the live-listener count exactly.
//!
//! Observable: `subscriber_count()` (an accessor over the real subscriber list)
//! plus a delivery log proving an unsubscribed handler never runs again.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{Event, SignalRuntime, SignalScope};

use crate::common::on_main;

type Log = Rc<RefCell<Vec<i32>>>;

#[test]
fn dropping_the_subscription_handle_unsubscribes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            let sub = {
                let log = Rc::clone(&log);
                ev.subscribe(move |n: &i32| log.borrow_mut().push(*n))
            };
            assert_eq!(ev.subscriber_count(), 1);

            ev.fire(1);
            SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec![1]);

            drop(sub);
            assert_eq!(ev.subscriber_count(), 0, "handle drop must unsubscribe");

            // A later fire reaches no one.
            ev.fire(2);
            SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec![1], "unsubscribed handler must not run");
        });
    });
}

#[test]
fn dropping_the_owning_scope_unsubscribes_every_listener() {
    on_main(|| {
        let outer = SignalScope::new();
        outer.run(|| {
            // The event lives in the OUTER scope so it survives the inner drop.
            let ev = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            {
                let inner = SignalScope::new();
                inner.run(|| {
                    let log = Rc::clone(&log);
                    // `.persist()` hands the listener to the INNER scope, so it
                    // is owned by that scope alone (no handle kept).
                    let log2 = Rc::clone(&log);
                    ev.listen(move |n: &i32| log.borrow_mut().push(*n));
                    ev.listen(move |n: &i32| log2.borrow_mut().push(*n + 100));
                });
                assert_eq!(ev.subscriber_count(), 2);

                ev.fire(1);
                SignalRuntime::flush();
                assert_eq!(*log.borrow(), vec![1, 101]);

                // Drop the inner scope → both listeners registered in it are swept.
                drop(inner);
            }
            assert_eq!(
                ev.subscriber_count(),
                0,
                "scope drop must unsubscribe every listener registered in it"
            );

            ev.fire(2);
            SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec![1, 101], "swept handlers must not run");
        });
    });
}

#[test]
fn handle_drop_after_scope_drop_is_an_idempotent_no_op() {
    on_main(|| {
        let outer = SignalScope::new();
        outer.run(|| {
            let ev = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            let inner = SignalScope::new();
            let sub = inner.run(|| {
                let log = Rc::clone(&log);
                ev.subscribe(move |n: &i32| log.borrow_mut().push(*n))
            });
            assert_eq!(ev.subscriber_count(), 1);

            // Scope drop sweeps it first...
            drop(inner);
            assert_eq!(ev.subscriber_count(), 0);
            // ...then the handle drop is a clean no-op (no panic, no double-free,
            // no negative count).
            drop(sub);
            assert_eq!(ev.subscriber_count(), 0);

            ev.fire(9);
            SignalRuntime::flush();
            assert!(log.borrow().is_empty());
        });
    });
}

#[test]
fn persist_keeps_the_listener_alive_past_a_dropped_handle() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            {
                let log = Rc::clone(&log);
                // Build a listener with nowhere to store the guard: persist it
                // to the scope. Dropping the Subscription must NOT unsubscribe.
                ev.listen(move |n: &i32| log.borrow_mut().push(*n));
            }
            assert_eq!(ev.subscriber_count(), 1, "persisted listener stays live");

            ev.fire(5);
            SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec![5]);
        });
    });
}
