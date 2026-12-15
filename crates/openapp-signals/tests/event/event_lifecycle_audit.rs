//! Audit regressions: queued delivery must preserve subscriber lifetime.

use crate::common::on_main;
use openapp_signals::{current_scope, Event, EventSubscription, SignalRuntime, SignalScope};
use std::{cell::RefCell, rc::Rc};

#[test]
fn self_unsubscribe_cancels_the_rest_of_an_already_queued_batch() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let event = Event::<i32>::new();
            let held = Rc::new(RefCell::new(None::<EventSubscription>));
            let seen = Rc::new(RefCell::new(Vec::new()));
            let held2 = held.clone();
            let seen2 = seen.clone();
            *held.borrow_mut() = Some(event.subscribe(move |n| {
                seen2.borrow_mut().push(*n);
                held2.borrow_mut().take();
            }));
            event.fire(1);
            event.fire(2);
            SignalRuntime::flush();
            assert_eq!(event.subscriber_count(), 0);
            assert_eq!(
                *seen.borrow(),
                vec![1],
                "delivery continued after unsubscribe"
            );
        });
    });
}

#[test]
fn subscriptions_created_by_a_handler_belong_to_its_registration_scope() {
    on_main(|| {
        let parent = Event::<()>::new();
        let child = Event::<()>::new();
        let scope = SignalScope::new();
        let owner = scope.run(current_scope);
        let observed_owner = Rc::new(RefCell::new(None));
        let held = Rc::new(RefCell::new(None::<EventSubscription>));
        let hits = Rc::new(RefCell::new(0));
        let obs = observed_owner.clone();
        let held2 = held.clone();
        let hits2 = hits.clone();
        let child2 = child.clone();
        scope.run(|| {
            parent.listen(move |_| {
                *obs.borrow_mut() = current_scope();
                let hits = hits2.clone();
                *held2.borrow_mut() = Some(child2.subscribe(move |_| *hits.borrow_mut() += 1));
            });
        });
        parent.fire(());
        SignalRuntime::flush();
        drop(scope);
        SignalRuntime::flush();
        let live_after_teardown = child.subscriber_count();
        child.fire(());
        SignalRuntime::flush();
        let hits_after_teardown = *hits.borrow();
        // Clean up even on the broken implementation before asserting.
        held.borrow_mut().take();
        assert_eq!(parent.subscriber_count(), 0);
        assert_eq!(
            (
                live_after_teardown,
                hits_after_teardown,
                *observed_owner.borrow() == owner
            ),
            (0, 0, true),
            "nested listener escaped its owner's scope and ran after teardown"
        );
    });
}
