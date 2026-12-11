//! WITNESS — `Event<T>` delivery (contracts 1 + 2).
//!
//! * Delivery is **not synchronous**: `fire` runs no handler; the handlers run
//!   only on the next `flush`, in its effect phase.
//! * Delivery is **same-frame**: every payload fired before a flush is
//!   delivered by that one flush.
//! * **Broadcast in registration order** across subscribers; **fire (FIFO)
//!   order** per subscriber.
//!
//! Observable: an ordered `Rc<RefCell<Vec<String>>>` log each handler appends
//! to — a real ordered transcript, never a bool or count proxy.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{Event, SignalRuntime, SignalScope};

use crate::common::on_main;

type Log = Rc<RefCell<Vec<String>>>;

#[test]
fn fire_delivers_nothing_until_flush_then_delivers_in_same_flush() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            let _sub = {
                let log = Rc::clone(&log);
                ev.subscribe(move |n: &i32| log.borrow_mut().push(format!("got:{n}")))
            };

            // Two fires, no flush yet — nothing has run.
            ev.fire(1);
            ev.fire(2);
            assert!(
                log.borrow().is_empty(),
                "fire must not deliver synchronously; got {:?}",
                log.borrow()
            );

            // A single flush delivers BOTH payloads, in fire order.
            SignalRuntime::flush();
            assert_eq!(
                *log.borrow(),
                vec!["got:1".to_string(), "got:2".to_string()]
            );
        });
    });
}

#[test]
fn broadcast_reaches_every_live_subscriber_in_registration_order() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<char>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            // Three subscribers, registered A, B, C.
            let _a = {
                let log = Rc::clone(&log);
                ev.subscribe(move |c: &char| log.borrow_mut().push(format!("A:{c}")))
            };
            let _b = {
                let log = Rc::clone(&log);
                ev.subscribe(move |c: &char| log.borrow_mut().push(format!("B:{c}")))
            };
            let _c = {
                let log = Rc::clone(&log);
                ev.subscribe(move |c: &char| log.borrow_mut().push(format!("C:{c}")))
            };

            ev.fire('x');
            SignalRuntime::flush();

            // One payload broadcast to all three, in registration order.
            assert_eq!(
                *log.borrow(),
                vec!["A:x".to_string(), "B:x".to_string(), "C:x".to_string()]
            );
        });
    });
}

#[test]
fn a_subscriber_added_after_a_fire_does_not_receive_that_fire() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            ev.fire(10); // no subscribers yet — nobody armed, nobody delivered

            let _late = {
                let log = Rc::clone(&log);
                ev.subscribe(move |n: &i32| log.borrow_mut().push(format!("late:{n}")))
            };

            SignalRuntime::flush();
            assert!(
                log.borrow().is_empty(),
                "a subscriber only receives events fired AFTER it subscribed; got {:?}",
                log.borrow()
            );

            // But it does receive a subsequent fire.
            ev.fire(11);
            SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec!["late:11".to_string()]);
        });
    });
}

#[test]
fn payload_is_moved_not_cloned_and_carries_non_clone_types() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A non-Clone payload proves `fire` moves the value (into an Rc)
            // and never requires `T: Clone`.
            struct NotClone(i32);
            let ev = Event::<NotClone>::new();
            let seen: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

            let _sub = {
                let seen = Rc::clone(&seen);
                ev.subscribe(move |p: &NotClone| seen.borrow_mut().push(p.0))
            };

            ev.fire(NotClone(7));
            ev.fire(NotClone(8));
            SignalRuntime::flush();
            assert_eq!(*seen.borrow(), vec![7, 8]);
        });
    });
}
