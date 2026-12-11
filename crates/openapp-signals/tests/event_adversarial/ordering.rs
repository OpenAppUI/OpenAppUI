use crate::common::on_main;
use openapp_signals::{
    derived, Event, EventSubscription, Signal, SignalRuntime as Rt, SignalScope,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[test]
fn model_based_churn_matches_fire_time_membership_fifo_and_registration_order() {
    on_main(|| {
        // Explicit deterministic seed range, never reduced by PROPTEST_CASES.
        for seed in 1..=128u64 {
            let scope = SignalScope::new();
            scope.run(|| {
                let ev = Event::<u32>::new();
                let actual = Rc::new(RefCell::new(Vec::new()));
                let mut model: Vec<(Option<EventSubscription>, Vec<u32>)> = Vec::new();
                let mut expected = Vec::new();
                let mut rng = seed;
                for step in 0..512u32 {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    match rng % 5 {
                        0 => {
                            let id = model.len();
                            let actual = actual.clone();
                            model.push((
                                Some(ev.subscribe(move |n| actual.borrow_mut().push((id, *n)))),
                                Vec::new(),
                            ));
                        }
                        1 if !model.is_empty() => {
                            let id = (rng as usize / 5) % model.len();
                            model[id].0.take();
                            model[id].1.clear();
                        }
                        2 | 3 => {
                            ev.fire(step);
                            for (sub, queue) in &mut model {
                                if sub.is_some() {
                                    queue.push(step);
                                }
                            }
                        }
                        _ => {
                            for (id, (sub, queue)) in model.iter_mut().enumerate() {
                                if sub.is_some() {
                                    expected.extend(queue.drain(..).map(|n| (id, n)));
                                }
                            }
                            Rt::flush();
                            assert_eq!(*actual.borrow(), expected, "seed={seed}, step={step}");
                        }
                    }
                    assert_eq!(
                        ev.subscriber_count(),
                        model.iter().filter(|s| s.0.is_some()).count()
                    );
                }
                for (id, (sub, queue)) in model.iter_mut().enumerate() {
                    if sub.is_some() {
                        expected.extend(queue.drain(..).map(|n| (id, n)));
                    }
                }
                Rt::flush();
                assert_eq!(*actual.borrow(), expected, "seed={seed}, final");
            });
        }
    });
}

#[test]
fn every_subscriber_can_refire_without_duplicates_or_fifo_inversion() {
    on_main(|| {
        for firer in 0..5 {
            let scope = SignalScope::new();
            scope.run(|| {
                let ev = Event::<u32>::new();
                let log = Rc::new(RefCell::new(vec![Vec::new(); 5]));
                for id in 0..5 {
                    let ev2 = ev.clone();
                    let log = log.clone();
                    ev.listen(move |n| {
                        log.borrow_mut()[id].push(*n);
                        if id == firer && *n == 0 {
                            ev2.fire(2);
                            ev2.fire(3);
                        }
                    });
                }
                ev.fire(0);
                ev.fire(1);
                Rt::flush();
                assert_eq!(*log.borrow(), vec![vec![0, 1, 2, 3]; 5], "firer={firer}");
            });
        }
    });
}

#[test]
fn register_then_refire_in_callback_delivers_only_new_payload_to_newcomer() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let held = Rc::new(RefCell::new(None));
            let log = Rc::new(RefCell::new(Vec::new()));
            let e = ev.clone();
            let h = held.clone();
            let l = log.clone();
            let _a = ev.subscribe(move |n| {
                l.borrow_mut().push((0, *n));
                if *n == 0 {
                    let l = l.clone();
                    *h.borrow_mut() = Some(e.subscribe(move |n| l.borrow_mut().push((1, *n))));
                    e.fire(2);
                }
            });
            ev.fire(0);
            ev.fire(1);
            Rt::flush();
            held.borrow_mut().take();
            assert_eq!(*log.borrow(), vec![(0, 0), (0, 1), (0, 2), (1, 2)]);
        });
    });
}

#[test]
fn cross_event_ring_with_finite_budget_delivers_every_hop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let events: Vec<_> = (0..4).map(|_| Event::<u32>::new()).collect();
            let log = Rc::new(RefCell::new(Vec::new()));
            for id in 0..4 {
                let next = events[(id + 1) % 4].clone();
                let l = log.clone();
                events[id].listen(move |n| {
                    l.borrow_mut().push((id, *n));
                    if *n < 11 {
                        next.fire(n + 1);
                    }
                });
            }
            events[0].fire(0);
            Rt::flush();
            assert_eq!(
                *log.borrow(),
                (0..12).map(|n| ((n % 4) as usize, n)).collect::<Vec<_>>()
            );
        });
    });
}

#[test]
fn nested_flush_cannot_invert_a_subscribers_fifo() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let log = Rc::new(RefCell::new(Vec::new()));
            let e = ev.clone();
            let l = log.clone();
            let _sub = ev.subscribe(move |n| {
                l.borrow_mut().push(*n);
                if *n == 0 {
                    e.fire(2);
                    Rt::flush();
                }
            });
            ev.fire(0);
            ev.fire(1);
            Rt::flush();
            assert_eq!(*log.borrow(), vec![0, 1, 2]);
        });
    });
}

#[test]
fn nested_flush_does_not_reenter_same_handler() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<u32>::new();
            let depth = Rc::new(Cell::new(0));
            let max = Rc::new(Cell::new(0));
            let e = ev.clone();
            let d = depth.clone();
            let m = max.clone();
            let _sub = ev.subscribe(move |n| {
                d.set(d.get() + 1);
                m.set(m.get().max(d.get()));
                if *n == 0 {
                    e.fire(1);
                    Rt::flush();
                }
                d.set(d.get() - 1);
            });
            ev.fire(0);
            Rt::flush();
            assert_eq!(max.get(), 1);
        });
    });
}

#[test]
fn handler_reads_and_writes_signals_without_replaying_payloads() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ev = Event::<()>::new();
            let state = Signal::new(1);
            let s = state.clone();
            let doubled = derived(move || s.get() * 2);
            let seen = Rc::new(RefCell::new(Vec::new()));
            let s = state.clone();
            let l = seen.clone();
            let _sub = ev.subscribe(move |_| {
                l.borrow_mut().push(doubled.get());
                s.set(10);
            });
            ev.fire(());
            Rt::flush();
            state.set(20);
            Rt::flush();
            Rt::flush();
            assert_eq!(*seen.borrow(), vec![2]);
        });
    });
}

#[test]
fn repeated_equal_payloads_are_not_coalesced() {
    on_main(|| {
        let ev = Event::<()>::new();
        let hits = Rc::new(Cell::new(0));
        let h = hits.clone();
        let _sub = ev.subscribe(move |_| h.set(h.get() + 1));
        for _ in 0..10_000 {
            ev.fire(());
        }
        Rt::flush();
        assert_eq!(hits.get(), 10_000);
        Rt::flush();
        assert_eq!(hits.get(), 10_000);
    });
}

#[test]
fn fire_without_listeners_does_not_replay_when_a_listener_arrives() {
    on_main(|| {
        let ev = Event::<u32>::new();
        ev.fire(0);
        ev.fire(1);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let l = seen.clone();
        let _sub = ev.subscribe(move |n| l.borrow_mut().push(*n));
        Rt::flush();
        ev.fire(2);
        Rt::flush();
        assert_eq!(*seen.borrow(), vec![2]);
    });
}
