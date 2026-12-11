use crate::common::on_main;
use openapp_signals::{
    current_scope, guarded_effect, Event, Signal, SignalRuntime as Rt, SignalScope,
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn listeners_in_two_scopes_observe_their_own_registration_scope() {
    on_main(|| {
        let ev = Event::<()>::new();
        let a = SignalScope::new();
        let b = SignalScope::new();
        let expected = vec![a.run(current_scope), b.run(current_scope)];
        let log = Rc::new(RefCell::new(Vec::new()));
        for scope in [&a, &b] {
            scope.run(|| {
                let log = log.clone();
                ev.listen(move |_| log.borrow_mut().push(current_scope()));
            });
        }
        ev.fire(());
        Rt::flush();
        assert_eq!(*log.borrow(), expected);
    });
}

#[test]
fn unrelated_flush_scope_does_not_replace_registration_scope() {
    on_main(|| {
        let a = SignalScope::new();
        let b = SignalScope::new();
        let ev = Event::<()>::new();
        let seen = Rc::new(RefCell::new(None));
        a.run(|| {
            let seen = seen.clone();
            ev.listen(move |_| *seen.borrow_mut() = current_scope());
        });
        ev.fire(());
        b.run(Rt::flush);
        assert_eq!(*seen.borrow(), a.run(current_scope));
    });
}

#[test]
fn nested_effect_stops_when_handler_owner_is_disposed() {
    on_main(|| {
        let owner = SignalScope::new();
        let trigger = Event::<()>::new();
        let state = Signal::new(0);
        let nested = Rc::new(RefCell::new(None));
        let hits = Rc::new(RefCell::new(Vec::new()));
        owner.run(|| {
            let nested = nested.clone();
            let state = state.clone();
            let hits = hits.clone();
            trigger.listen(move |_| {
                let state = state.clone();
                let hits = hits.clone();
                *nested.borrow_mut() =
                    Some(guarded_effect(move || hits.borrow_mut().push(state.get())));
            });
        });
        trigger.fire(());
        Rt::flush();
        drop(owner);
        state.set(1);
        Rt::flush();
        nested.borrow_mut().take();
        assert_eq!(*hits.borrow(), vec![0]);
    });
}

#[test]
fn explicit_scope_inside_handler_takes_precedence_and_cleans_up() {
    on_main(|| {
        let outer = SignalScope::new();
        let inner = Rc::new(SignalScope::new());
        let ev = Event::<()>::new();
        let child = Event::<()>::new();
        let seen = Rc::new(RefCell::new(None));
        let expected = inner.run(current_scope);
        outer.run(|| {
            let inner = inner.clone();
            let child = child.clone();
            let seen = seen.clone();
            ev.listen(move |_| {
                inner.run(|| {
                    *seen.borrow_mut() = current_scope();
                    child.listen(|_| {});
                })
            });
        });
        ev.fire(());
        Rt::flush();
        drop(outer);
        drop(inner);
        Rt::flush();
        assert_eq!(*seen.borrow(), expected);
        assert_eq!(child.subscriber_count(), 0);
    });
}

#[test]
fn nested_event_itself_may_outlive_handler_owner_with_external_subscriber() {
    on_main(|| {
        let owner = SignalScope::new();
        let outer = Event::<()>::new();
        let slot = Rc::new(RefCell::new(None));
        owner.run(|| {
            let slot = slot.clone();
            outer.listen(move |_| *slot.borrow_mut() = Some(Event::<u32>::new()));
        });
        outer.fire(());
        Rt::flush();
        let child = slot.borrow_mut().take().unwrap();
        drop(owner);
        let log = Rc::new(RefCell::new(Vec::new()));
        let l = log.clone();
        let _sub = child.subscribe(move |n| l.borrow_mut().push(*n));
        child.fire(7);
        Rt::flush();
        assert_eq!(*log.borrow(), vec![7]);
    });
}
