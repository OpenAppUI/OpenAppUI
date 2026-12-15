use crate::common::on_main;
use openapp_signals::{Event, SignalRuntime as Rt, SignalScope};
use std::{
    cell::{Cell, RefCell},
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
};

fn catches_flush() -> bool {
    catch_unwind(AssertUnwindSafe(Rt::flush)).is_err()
}

#[test]
fn same_event_recovers_after_one_shot_handler_panic() {
    on_main(|| {
        let ev = Event::<u32>::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let l = seen.clone();
        let _sub = ev.subscribe(move |n| {
            l.borrow_mut().push(*n);
            if *n == 0 {
                panic!("one-shot fault");
            }
        });
        ev.fire(0);
        assert!(catches_flush());
        Rt::take_panic_origin();
        ev.fire(1);
        Rt::flush();
        Rt::flush();
        assert_eq!(*seen.borrow(), vec![0, 1]);
    });
}

#[test]
fn panic_completes_later_subscribers_without_poisoning_the_event() {
    on_main(|| {
        let ev = Event::<u32>::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let a = ev.subscribe(|n| {
            if *n == 0 {
                panic!("first listener");
            }
        });
        let l = seen.clone();
        let _b = ev.subscribe(move |n| l.borrow_mut().push(*n));
        ev.fire(0);
        assert!(catches_flush());
        Rt::take_panic_origin();
        // Delivery stays healthy after the panic.
        assert_eq!(*seen.borrow(), vec![0]);
        drop(a);
        ev.fire(1);
        Rt::flush();
        assert_eq!(
            *seen.borrow(),
            vec![0, 1],
            "healthy delivery is neither lost nor replayed on a fresh fire"
        );
    });
}

#[test]
fn panic_discards_backlog_without_requiring_another_fire() {
    on_main(|| {
        let ev = Event::<u32>::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let a = ev.subscribe(|_| panic!("first listener"));
        let l = seen.clone();
        let b = ev.subscribe(move |n| l.borrow_mut().push(*n));
        ev.fire(0);
        ev.fire(1);
        assert!(catches_flush());
        Rt::take_panic_origin();
        drop(a);
        Rt::flush();
        assert_eq!(*seen.borrow(), vec![0, 1]);
        assert!(!Rt::has_pending());
        drop(b);
        assert_eq!(ev.subscriber_count(), 0);
    });
}

#[test]
fn panic_origin_identifies_the_event_and_is_consumed_once() {
    on_main(|| {
        Rt::take_panic_origin();
        let ev = Event::<()>::new();
        let _s = ev.subscribe(|_| panic!("handler fault"));
        ev.fire(());
        assert!(catches_flush());
        let origin = Rt::take_panic_origin().expect("event panic provenance");
        assert_eq!(origin.event_id, Some(ev.id().as_u64()));
        assert!(Rt::take_panic_origin().is_none());
    });
}

#[test]
fn nested_event_panic_reports_inner_event() {
    on_main(|| {
        Rt::take_panic_origin();
        let a = Event::<()>::new();
        let b = Event::<()>::new();
        let b2 = b.clone();
        let _a = a.subscribe(move |_| {
            b2.fire(());
            Rt::flush();
        });
        let _b = b.subscribe(|_| panic!("inner event fault"));
        a.fire(());
        assert!(catches_flush());
        let origin = Rt::take_panic_origin().expect("nested panic provenance");
        assert_eq!(origin.event_id, Some(b.id().as_u64()));
    });
}

#[test]
fn owner_teardown_after_panic_reclaims_dispatcher_and_subscribers() {
    on_main(|| {
        Rt::flush();
        Rt::drain_graveyard();
        let baseline = (Rt::signal_count(), Rt::effect_count());
        let scope = SignalScope::new();
        let ev = scope.run(|| {
            let ev = Event::<u32>::new();
            ev.listen(|_| panic!("fault"));
            ev.listen(|_| {});
            ev
        });
        ev.fire(1);
        ev.fire(2);
        assert!(catches_flush());
        Rt::take_panic_origin();
        drop(scope);
        drop(ev);
        Rt::flush();
        Rt::drain_graveyard();
        assert_eq!((Rt::signal_count(), Rt::effect_count()), baseline);
    });
}

#[test]
fn cycle_quarantine_is_quiescent_and_same_event_can_deliver_again() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let running = Rc::new(Cell::new(true));
            let log = Rc::new(RefCell::new(Vec::new()));
            let l = log.clone();
            let r = running.clone();
            let e = ev.clone();
            let _sub = ev.subscribe(move |n| {
                l.borrow_mut().push(*n);
                if r.get() {
                    e.fire(n + 1);
                }
            });
            ev.fire(0);
            let panicked = catches_flush();
            assert_eq!(panicked, cfg!(debug_assertions));
            Rt::take_panic_origin();
            let pending = Rt::has_pending();
            running.set(false);
            log.borrow_mut().clear();
            ev.fire(999);
            Rt::flush();
            assert_eq!(*log.borrow(), vec![999], "quarantined payload replayed");
            assert!(!pending);
            assert_eq!(log.borrow().iter().filter(|n| **n == 999).count(), 1);
        });
    });
}
