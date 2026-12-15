//! Hot reload tier 3 — `hot_call` runs a callback through the same patchable
//! wrapper as the window bodies (feature `hot-patch`), for code no body
//! reaches: an effect, timer or task created once, outside every body. With
//! the feature off it is a plain call.

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime};
use openapp_test_worker::on_main;
use openapp_widget::hot_call;

#[test]
fn hot_call_runs_the_callback_once_and_returns_its_value() {
    let mut runs = 0;
    let out = hot_call(|| {
        runs += 1;
        Some(runs * 10)
    });
    assert_eq!(out, Some(10), "the callback's value comes back");
    assert_eq!(runs, 1, "one call runs the callback once");
}

#[test]
fn a_long_lived_effect_can_route_its_work_through_hot_call() {
    on_main(|| {
        let count = Signal::new(1_i32);
        let seen = Rc::new(Cell::new(0));
        let _summary = guarded_effect({
            let (count, seen) = (count.clone(), Rc::clone(&seen));
            move || seen.set(hot_call(|| count.get() * 2))
        });
        assert_eq!(
            seen.get(),
            2,
            "the effect's first run went through hot_call"
        );
        count.set(5);
        SignalRuntime::flush();
        assert_eq!(seen.get(), 10, "every rerun goes through hot_call too");
    });
}
