use openapp_signals::{derived, guarded_effect, Event, Signal, SignalRuntime};
use std::{cell::RefCell, rc::Rc};

#[test]
fn preparation_updates_derived_and_preserves_effect_event_and_window_work() {
    let source = Signal::new(2_i32);
    let computed = derived({
        let source = source.clone();
        move || source.get() * 3
    });
    let effects = Rc::new(RefCell::new(Vec::new()));
    let _effect = guarded_effect({
        let computed = computed.clone();
        let effects = effects.clone();
        move || effects.borrow_mut().push(computed.get())
    });
    let event = Event::<i32>::new();
    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = event.subscribe({
        let events = events.clone();
        move |value| events.borrow_mut().push(*value)
    });
    effects.borrow_mut().clear();
    source.set(7);
    assert!(SignalRuntime::has_pending_derived());
    event.fire(42);
    SignalRuntime::mark_pending_paint_for(123);
    SignalRuntime::mark_pending_paint_for(456);
    SignalRuntime::settle_derived();
    assert_eq!(computed.get(), 21);
    assert!(!SignalRuntime::has_pending_derived());
    assert!(effects.borrow().is_empty());
    assert!(events.borrow().is_empty());
    assert!(SignalRuntime::owner_has_pending_paint(123));
    assert!(SignalRuntime::owner_has_pending_paint(456));
    assert!(SignalRuntime::has_pending());
    SignalRuntime::flush_for(123);
    assert_eq!(*effects.borrow(), vec![21]);
    assert_eq!(*events.borrow(), vec![42]);
    assert!(SignalRuntime::owner_has_pending_paint(456));
}

#[test]
fn preparation_tracks_conditional_dependencies_and_nested_deriveds() {
    let choose = Signal::new(true);
    let a = Signal::new(2_i32);
    let b = Signal::new(7_i32);
    let first = derived({
        let choose = choose.clone();
        let a = a.clone();
        let b = b.clone();
        move || if choose.get() { a.get() } else { b.get() }
    });
    let second = derived({
        let first = first.clone();
        move || first.get() * 10
    });
    choose.set(false);
    b.set(9);
    SignalRuntime::settle_derived();
    assert_eq!(second.get(), 90);
    a.set(100);
    SignalRuntime::settle_derived();
    assert_eq!(second.get(), 90);
    b.set(11);
    SignalRuntime::settle_derived();
    assert_eq!(second.get(), 110);
}

#[test]
fn preparation_inside_derived_is_guarded_and_does_not_publish_effects() {
    let source = Signal::new(1_i32);
    let computed = derived({
        let source = source.clone();
        move || {
            let value = source.get();
            SignalRuntime::settle_derived();
            value * 2
        }
    });
    let seen = Rc::new(RefCell::new(Vec::new()));
    let _effect = guarded_effect({
        let computed = computed.clone();
        let seen = seen.clone();
        move || seen.borrow_mut().push(computed.get())
    });
    seen.borrow_mut().clear();
    source.set(5);
    SignalRuntime::settle_derived();
    assert_eq!(computed.get(), 10);
    assert!(seen.borrow().is_empty());
    SignalRuntime::flush();
    assert_eq!(*seen.borrow(), vec![10]);
}

#[test]
fn runaway_preparation_is_bounded_and_keeps_event_delivery_queued() {
    use std::cell::Cell;
    let source = Signal::new(0_i32);
    let runaway = Rc::new(Cell::new(false));
    let _computed = derived({
        let source = source.clone();
        let runaway = runaway.clone();
        move || {
            let value = source.get();
            if runaway.get() {
                source.set(value + 1);
            }
            value
        }
    });
    let event = Event::<i32>::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let _sub = event.subscribe({
        let seen = seen.clone();
        move |value| seen.borrow_mut().push(*value)
    });
    event.fire(17);
    runaway.set(true);
    source.set(1);
    let outcome =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::settle_derived));
    assert_eq!(outcome.is_err(), cfg!(debug_assertions));
    assert!(SignalRuntime::last_flush_report().quarantined > 0);
    assert!(seen.borrow().is_empty());
    runaway.set(false);
    SignalRuntime::flush();
    assert_eq!(*seen.borrow(), vec![17]);
}
