//! w7-17 Event panic policy: finish healthy listeners, re-raise the first
//! panic, and restore state for the next delivery.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_signals::{Event, SignalRuntime, SignalScope};

use crate::common::on_main;

#[test]
fn a_panicking_handler_propagates_and_leaves_the_runtime_usable() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let _sub = ev.subscribe(|n: &i32| {
                if *n == 0 {
                    panic!("subscriber blew up on {n}");
                }
            });

            ev.fire(0);
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush));
            assert!(
                outcome.is_err(),
                "a subscriber panic must propagate to the flush caller (reported)"
            );

            // The event is unharmed: its subscriber is still counted, and a
            // fresh non-panicking event delivers normally.
            assert_eq!(ev.subscriber_count(), 1);

            let quiet = Event::<i32>::new();
            let seen = Rc::new(Cell::new(0));
            let _q = {
                let seen = Rc::clone(&seen);
                quiet.subscribe(move |n: &i32| seen.set(seen.get() + n))
            };
            quiet.fire(5);
            SignalRuntime::flush();
            assert_eq!(
                seen.get(),
                5,
                "runtime must stay usable after a subscriber panic"
            );
        });
    });
}

#[test]
fn a_panicking_handler_completes_the_remaining_handlers_in_that_flush() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<i32>::new();
            let spy: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

            // A registered FIRST (collected ahead of B); it records then panics.
            let _a = {
                let spy = Rc::clone(&spy);
                ev.subscribe(move |_n: &i32| {
                    spy.borrow_mut().push("A");
                    panic!("A fails during delivery");
                })
            };
            let _b = {
                let spy = Rc::clone(&spy);
                ev.subscribe(move |_n: &i32| spy.borrow_mut().push("B"))
            };

            ev.fire(1);
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush));
            assert!(outcome.is_err());

            // B completes before propagation.
            assert_eq!(
                *spy.borrow(),
                vec!["A", "B"],
                "the panic reaches the caller after B completes"
            );
        });
    });
}
