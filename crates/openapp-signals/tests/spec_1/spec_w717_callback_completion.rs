//! w7-17: finish healthy callbacks, restore state, then re-raise the first panic.
use openapp_signals::{guarded_effect, Event, Signal, SignalRuntime, SignalScope};
use openapp_test_worker::on_main;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
fn caught(f: impl FnOnce()) -> String {
    let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .expect_err("user panic must re-raise");
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}
// SEAM-TEST-TAXONOMY: cell=D10 × L1; kind=behavioural; mechanism=one effect panic does not prevent a healthy effect from completing the current delivery
#[test]
fn an_effect_panic_finishes_healthy_effects_before_rethrowing() {
    on_main(|| {
        SignalScope::new().run(|| {
            let trigger = Signal::new(0);
            let armed = Signal::new(true);
            let seen = Rc::new(RefCell::new(Vec::new()));
            let _bad = {
                let trigger = trigger.clone();
                let armed = armed.clone();
                let seen = seen.clone();
                guarded_effect(move || {
                    if trigger.get() > 0 {
                        seen.borrow_mut().push("bad");
                        if armed.get() {
                            panic!("first effect");
                        }
                    }
                })
            };
            let _good = {
                let trigger = trigger.clone();
                let seen = seen.clone();
                guarded_effect(move || {
                    if trigger.get() > 0 {
                        seen.borrow_mut().push("good");
                    }
                })
            };
            trigger.set(1);
            assert_eq!(caught(SignalRuntime::flush), "first effect");
            assert_eq!(
                &*seen.borrow(),
                &["bad", "good"],
                "w7-17: healthy delivery completes before propagation"
            );
            armed.set(false);
            trigger.set(2);
            SignalRuntime::flush();
            assert_eq!(
                &*seen.borrow(),
                &["bad", "good", "bad", "good"],
                "next delivery remains usable"
            );
        });
    });
}
// SEAM-TEST-TAXONOMY: cell=D10 × L1; kind=behavioural; mechanism=multiple panicking event listeners still deliver queued data to the healthy listener and re-raise only the first payload
#[test]
fn event_delivery_finishes_healthy_listeners_and_rethrows_the_first_panic() {
    on_main(|| {
        SignalScope::new().run(|| {
            let event = Event::<i32>::new();
            let seen = Rc::new(RefCell::new(Vec::new()));
            let _first = event.subscribe(|_| panic!("first event"));
            let _later = event.subscribe(|_| panic!("later event"));
            let _healthy = {
                let seen = seen.clone();
                event.subscribe(move |n| seen.borrow_mut().push(*n))
            };
            event.fire(1);
            event.fire(2);
            assert_eq!(caught(SignalRuntime::flush), "first event");
            assert_eq!(
                &*seen.borrow(),
                &[1, 2],
                "w7-17: healthy subscriber receives every queued payload"
            );
        });
    });
}
// SEAM-TEST-TAXONOMY: cell=D10 × L1; kind=behavioural; mechanism=a failed self-writing effect is not retried indefinitely in one delivery while other effects consume its committed writes
#[test]
fn a_panicking_self_write_does_not_wedge_the_delivery() {
    on_main(|| {
        SignalScope::new().run(|| {
            let value = Signal::new(0);
            let bad_runs = Rc::new(Cell::new(0));
            let latest = Rc::new(Cell::new(0));
            let _bad = {
                let value = value.clone();
                let runs = bad_runs.clone();
                guarded_effect(move || {
                    let current = value.get();
                    if current > 0 {
                        runs.set(runs.get() + 1);
                        value.set(current + 1);
                        panic!("self write");
                    }
                })
            };
            let _healthy = {
                let value = value.clone();
                let latest = latest.clone();
                guarded_effect(move || latest.set(value.get()))
            };
            value.set(1);
            assert_eq!(caught(SignalRuntime::flush), "self write");
            assert_eq!(
                bad_runs.get(),
                1,
                "failed effect runs at most once in this delivery"
            );
            assert_eq!(
                latest.get(),
                2,
                "healthy effect observes the committed write"
            );
            assert!(
                !SignalRuntime::has_pending(),
                "failure does not leave a busy-loop residual"
            );
        });
    });
}
