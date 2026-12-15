use crate::common::on_main;
use openapp_signals::{Event, EventSubscription, SignalRuntime as Rt, SignalScope};
use std::{cell::RefCell, rc::Rc};

#[test]
fn dropping_own_scope_mid_batch_stops_self_and_siblings() {
    on_main(|| {
        let ev = Event::<u32>::new();
        let owner = Rc::new(RefCell::new(Some(SignalScope::new())));
        let log = Rc::new(RefCell::new(Vec::new()));
        owner.borrow().as_ref().unwrap().run(|| {
            let owner = owner.clone();
            let log1 = log.clone();
            ev.listen(move |n| {
                log1.borrow_mut().push((0, *n));
                owner.borrow_mut().take();
            });
            let log = log.clone();
            ev.listen(move |n| log.borrow_mut().push((1, *n)));
        });
        ev.fire(1);
        ev.fire(2);
        ev.fire(3);
        Rt::flush();
        assert_eq!(ev.subscriber_count(), 0);
        assert_eq!(*log.borrow(), vec![(0, 1)]);
    });
}

#[test]
fn self_unsubscribe_then_refire_does_not_deliver_old_batch_tail() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let held = Rc::new(RefCell::new(None::<EventSubscription>));
            let log = Rc::new(RefCell::new(Vec::new()));
            let h = held.clone();
            let l = log.clone();
            let e = ev.clone();
            *held.borrow_mut() = Some(ev.subscribe(move |n| {
                l.borrow_mut().push((0, *n));
                h.borrow_mut().take();
                if *n == 1 {
                    e.fire(3);
                }
            }));
            let l = log.clone();
            let _b = ev.subscribe(move |n| l.borrow_mut().push((1, *n)));
            ev.fire(1);
            ev.fire(2);
            Rt::flush();
            assert_eq!(*log.borrow(), vec![(0, 1), (1, 1), (1, 2), (1, 3)]);
        });
    });
}

#[test]
fn replacement_after_self_unsubscribe_does_not_inherit_old_payloads() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let held = Rc::new(RefCell::new(None::<EventSubscription>));
            let log = Rc::new(RefCell::new(Vec::new()));
            let h = held.clone();
            let l = log.clone();
            let e = ev.clone();
            *held.borrow_mut() = Some(ev.subscribe(move |n| {
                l.borrow_mut().push((0, *n));
                if *n == 1 {
                    h.borrow_mut().take();
                    let l = l.clone();
                    *h.borrow_mut() = Some(e.subscribe(move |n| l.borrow_mut().push((1, *n))));
                    e.fire(3);
                }
            }));
            ev.fire(1);
            ev.fire(2);
            Rt::flush();
            held.borrow_mut().take();
            assert_eq!(*log.borrow(), vec![(0, 1), (1, 3)]);
        });
    });
}

#[test]
fn dropping_all_subscribers_mid_batch_cancels_every_remaining_delivery() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let subs = Rc::new(RefCell::new(Vec::<EventSubscription>::new()));
            let log = Rc::new(RefCell::new(Vec::new()));
            for id in 0..4 {
                let s = subs.clone();
                let l = log.clone();
                subs.borrow_mut().push(ev.subscribe(move |n| {
                    l.borrow_mut().push((id, *n));
                    s.borrow_mut().clear();
                }));
            }
            ev.fire(1);
            ev.fire(2);
            Rt::flush();
            assert_eq!(ev.subscriber_count(), 0);
            assert_eq!(*log.borrow(), vec![(0, 1)]);
        });
    });
}

#[test]
fn one_window_disposing_another_cancels_that_windows_whole_batch() {
    on_main(|| {
        let ev = Event::<u32>::new();
        let a = SignalScope::new();
        let b = Rc::new(RefCell::new(Some(SignalScope::new())));
        let log = Rc::new(RefCell::new(Vec::new()));
        a.run(|| {
            let b = b.clone();
            let log = log.clone();
            ev.listen(move |n| {
                log.borrow_mut().push(*n);
                b.borrow_mut().take();
            });
        });
        b.borrow().as_ref().unwrap().run(|| {
            ev.listen(|_| panic!("disposed window received event"));
        });
        ev.fire(1);
        ev.fire(2);
        Rt::flush();
        assert_eq!(*log.borrow(), vec![1, 2]);
        assert_eq!(ev.subscriber_count(), 1);
    });
}

#[test]
fn dropping_event_creation_scope_does_not_cancel_surviving_listener() {
    on_main(|| {
        let creation = SignalScope::new();
        let ev = creation.run(Event::<u32>::new);
        let listener = SignalScope::new();
        let log = Rc::new(RefCell::new(Vec::new()));
        listener.run(|| {
            let log = log.clone();
            ev.listen(move |n| log.borrow_mut().push(*n));
        });
        ev.fire(1);
        drop(creation);
        Rt::flush();
        ev.fire(2);
        Rt::flush();
        assert_eq!(*log.borrow(), vec![1, 2]);
    });
}

#[test]
fn last_event_handle_can_drop_before_queued_delivery() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let log = Rc::new(RefCell::new(Vec::new()));
            let l = log.clone();
            let _sub = ev.subscribe(move |n| l.borrow_mut().push(*n));
            ev.fire(1);
            ev.fire(2);
            drop(ev);
            Rt::flush();
            assert_eq!(*log.borrow(), vec![1, 2]);
        });
    });
}

#[test]
fn last_event_and_subscription_drop_inside_handler_reclaims_graph() {
    on_main(|| {
        Rt::flush();
        Rt::drain_graveyard();
        let baseline = (Rt::signal_count(), Rt::effect_count());
        let ev = Event::<()>::new();
        let event_slot = Rc::new(RefCell::new(Some(ev.clone())));
        let sub_slot = Rc::new(RefCell::new(None::<EventSubscription>));
        let e = event_slot.clone();
        let s = sub_slot.clone();
        *sub_slot.borrow_mut() = Some(ev.subscribe(move |_| {
            e.borrow_mut().take();
            s.borrow_mut().take();
        }));
        ev.fire(());
        drop(ev);
        Rt::flush();
        Rt::drain_graveyard();
        assert_eq!((Rt::signal_count(), Rt::effect_count()), baseline);
    });
}
