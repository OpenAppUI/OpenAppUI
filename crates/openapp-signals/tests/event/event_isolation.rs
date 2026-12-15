//! WITNESS — `Event<T>` scope / window isolation (contract 6).
//!
//! An `Event`'s backing node is a real [`Signal`], so it inherits `Signal`'s
//! isolation by construction. Observed here at the layer that owns it:
//!
//! * Two events are **independent** — firing one delivers to its subscribers
//!   only.
//! * **Window-teardown isolation** (the signals-layer analog of a window
//!   close): an event + listeners registered in scope A can be torn down
//!   without disturbing an event + listeners in scope B.
//! * The **wake channel is the global signal channel**: `fire` arms
//!   [`SignalRuntime::has_pending`] and a `flush` clears it, exactly as a plain
//!   `Signal::set` does — nothing event-specific in the wake path.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{Event, SignalRuntime, SignalScope};

use crate::common::on_main;

type Log = Rc<RefCell<Vec<String>>>;

#[test]
fn two_events_are_independent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Event::<i32>::new();
            let b = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            let _sa = {
                let log = Rc::clone(&log);
                a.subscribe(move |n: &i32| log.borrow_mut().push(format!("a:{n}")))
            };
            let _sb = {
                let log = Rc::clone(&log);
                b.subscribe(move |n: &i32| log.borrow_mut().push(format!("b:{n}")))
            };

            a.fire(1);
            SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec!["a:1".to_string()]);

            b.fire(2);
            SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec!["a:1".to_string(), "b:2".to_string()]);

            assert_ne!(a.id(), b.id(), "distinct events have distinct identities");
        });
    });
}

#[test]
fn tearing_down_one_window_scope_leaves_the_other_events_intact() {
    on_main(|| {
        // Model two windows as two sibling scopes under a host scope.
        let host = SignalScope::new();
        host.run(|| {
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            // Window A: its own event + listener, both owned by scope A.
            let window_a = SignalScope::new();
            let ev_a = window_a.run(|| {
                let ev = Event::<i32>::new();
                let log = Rc::clone(&log);
                ev.listen(move |n: &i32| log.borrow_mut().push(format!("A:{n}")));
                ev
            });

            // Window B: independent event + listener owned by scope B.
            let window_b = SignalScope::new();
            let ev_b = window_b.run(|| {
                let ev = Event::<i32>::new();
                let log = Rc::clone(&log);
                ev.listen(move |n: &i32| log.borrow_mut().push(format!("B:{n}")));
                ev
            });

            ev_a.fire(1);
            ev_b.fire(2);
            SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec!["A:1".to_string(), "B:2".to_string()]);

            // "Close" window A — drop its scope. B is untouched.
            drop(window_a);
            assert_eq!(
                ev_a.subscriber_count(),
                0,
                "A's listener swept with its scope"
            );
            assert_eq!(ev_b.subscriber_count(), 1, "B's listener is undisturbed");

            log.borrow_mut().clear();
            ev_a.fire(9); // no listener left on A
            ev_b.fire(3);
            SignalRuntime::flush();
            assert_eq!(
                *log.borrow(),
                vec!["B:3".to_string()],
                "A's teardown must not affect B's delivery"
            );

            drop(window_b);
        });
    });
}

#[test]
fn fire_arms_the_same_global_wake_channel_as_a_plain_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let _sub = ev.subscribe(|_n: &i32| {});

            // Quiescent to start.
            SignalRuntime::flush();
            assert!(!SignalRuntime::has_pending());

            // A fire arms the wake, exactly like a Signal::set.
            ev.fire(1);
            assert!(
                SignalRuntime::has_pending(),
                "fire must arm has_pending so the host wakes to deliver"
            );

            // The delivering flush clears it.
            SignalRuntime::flush();
            assert!(!SignalRuntime::has_pending());
        });
    });
}
