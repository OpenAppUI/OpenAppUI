use crate::common::on_main;
use openapp_signals::{derived, guarded_effect, Event, Signal, SignalRuntime as Rt, SignalScope};
use std::{
    cell::{Cell, RefCell},
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
};

#[test]
fn geometry_derived_settlement_preserves_event_delivery_boundary() {
    on_main(|| {
        let state = Signal::new(1);
        let s = state.clone();
        let d = derived(move || s.get() * 2);
        let ev = Event::<u32>::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let l = seen.clone();
        let _sub = ev.subscribe(move |n| l.borrow_mut().push(*n));
        ev.fire(1);
        state.set(2);
        Rt::settle_derived();
        assert_eq!(d.get(), 4);
        assert!(seen.borrow().is_empty());
        ev.fire(2);
        Rt::settle_derived();
        assert!(seen.borrow().is_empty());
        Rt::flush();
        assert_eq!(*seen.borrow(), vec![1, 2]);
    });
}

#[test]
fn cancelled_subscription_does_not_leave_an_idle_wake() {
    on_main(|| {
        Rt::flush();
        let ev = Event::<()>::new();
        let sub = ev.subscribe(|_| {});
        ev.fire(());
        drop(sub);
        Rt::flush();
        assert!(!Rt::has_pending());
        ev.fire(());
        assert!(!Rt::has_pending());
    });
}

#[test]
fn alternating_handler_read_dependencies_cannot_lose_event_wakes() {
    on_main(|| {
        let ev = Event::<bool>::new();
        let a = Signal::new(10);
        let b = Signal::new(20);
        let hits = Rc::new(RefCell::new(Vec::new()));
        let h = hits.clone();
        let aa = a.clone();
        let bb = b.clone();
        let _sub = ev.subscribe(move |n| h.borrow_mut().push(if *n { aa.get() } else { bb.get() }));
        ev.fire(true);
        Rt::flush();
        a.set(11);
        Rt::flush();
        ev.fire(false);
        Rt::flush();
        b.set(21);
        Rt::flush();
        ev.fire(true);
        ev.fire(false);
        Rt::flush();
        assert_eq!(*hits.borrow(), vec![10, 20, 11, 21]);
    });
}

#[test]
fn event_to_effect_to_event_feedback_terminates_exactly_once() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let state = Signal::new(0);
            let log = Rc::new(RefCell::new(Vec::new()));
            let l = log.clone();
            let s = state.clone();
            let _sub = ev.subscribe(move |n| {
                l.borrow_mut().push(*n);
                s.set(*n);
            });
            let e = ev.clone();
            let s = state.clone();
            let _effect = guarded_effect(move || {
                let n = s.get();
                if n > 0 && n < 4 {
                    e.fire(n + 1);
                }
            });
            ev.fire(1);
            Rt::flush();
            assert_eq!(*log.borrow(), vec![1, 2, 3, 4]);
        });
    });
}

#[test]
fn nested_flush_without_refire_does_not_redeliver_current_batch() {
    on_main(|| {
        let ev = Event::<u32>::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let l = seen.clone();
        let _s = ev.subscribe(move |n| {
            l.borrow_mut().push(*n);
            Rt::flush();
        });
        ev.fire(0);
        ev.fire(1);
        ev.fire(2);
        Rt::flush();
        assert_eq!(*seen.borrow(), vec![0, 1, 2]);
    });
}

#[test]
fn cross_event_nested_flush_does_not_invert_original_event_fifo() {
    on_main(|| {
        let a = Event::<u32>::new();
        let b = Event::<()>::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let l = seen.clone();
        let b2 = b.clone();
        let _a = a.subscribe(move |n| {
            l.borrow_mut().push(*n);
            if *n == 0 {
                b2.fire(());
                Rt::flush();
            }
        });
        let a2 = a.clone();
        let _b = b.subscribe(move |_| {
            a2.fire(2);
            Rt::flush();
        });
        a.fire(0);
        a.fire(1);
        Rt::flush();
        assert_eq!(*seen.borrow(), vec![0, 1, 2]);
    });
}

#[test]
fn nested_flush_cycle_remains_bounded_and_graph_recovers() {
    on_main(|| {
        let ev = Event::<()>::new();
        let count = Rc::new(Cell::new(0));
        let c = count.clone();
        let e = ev.clone();
        let sub = ev.subscribe(move |_| {
            c.set(c.get() + 1);
            e.fire(());
            Rt::flush();
        });
        ev.fire(());
        let panicked = catch_unwind(AssertUnwindSafe(Rt::flush)).is_err();
        Rt::take_panic_origin();
        drop(sub);
        Rt::flush();
        assert_eq!(panicked, cfg!(debug_assertions));
        assert!(count.get() <= 9);
        assert!(!Rt::has_pending());
        let hits = Rc::new(Cell::new(0));
        let h = hits.clone();
        let _healthy = ev.subscribe(move |_| h.set(h.get() + 1));
        ev.fire(());
        Rt::flush();
        assert_eq!(hits.get(), 1);
    });
}

#[test]
fn event_handles_and_payloads_reclaim_under_repeated_callback_teardown() {
    on_main(|| {
        Rt::flush();
        Rt::drain_graveyard();
        let base = (Rt::signal_count(), Rt::effect_count());
        for _ in 0..crate::common::scaled(1000) {
            let owner = Rc::new(RefCell::new(Some(SignalScope::new())));
            let ev = Event::<()>::new();
            owner.borrow().as_ref().unwrap().run(|| {
                let o = owner.clone();
                let e = ev.clone();
                ev.listen(move |_| {
                    o.borrow_mut().take();
                    let _ = e.id();
                });
            });
            ev.fire(());
            Rt::flush();
            drop(ev);
            drop(owner);
            Rt::drain_graveyard();
            assert_eq!((Rt::signal_count(), Rt::effect_count()), base);
        }
    });
}
