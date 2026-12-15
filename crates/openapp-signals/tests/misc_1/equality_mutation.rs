use openapp_signals::{derived, Event, ReadObserver, Signal, SignalRuntime};
use std::{
    cell::{Cell, RefCell},
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
};

fn observe<T: Clone + 'static>(source: &Signal<T>) -> ReadObserver {
    let observer = ReadObserver::new();
    let served = observer.revision();
    observer.track(|| source.get());
    observer.acknowledge(served);
    observer
}
#[test]
fn equal_set_and_update_create_no_pending_work() {
    let source = Signal::new(vec![1, 2]);
    let observer = observe(&source);
    SignalRuntime::flush();
    let revision = observer.revision();
    assert!(!source.set_if_changed(vec![1, 2]));
    assert!(!source.update_if_changed(|value| {
        value.push(3);
        value.pop();
    }));
    assert_eq!(observer.revision(), revision);
    assert!(!observer.is_dirty());
    assert!(!SignalRuntime::has_pending());
}
#[test]
fn changed_snapshot_publishes_once_and_updates_retained_derived() {
    let source = Signal::new(1);
    let runs = Rc::new(Cell::new(0));
    let value = derived({
        let source = source.clone();
        let runs = runs.clone();
        move || {
            runs.set(runs.get() + 1);
            source.get() * 2
        }
    });
    assert_eq!(value.get(), 2);
    let before = runs.get();
    assert!(source.update_if_changed(|n| *n += 1));
    SignalRuntime::settle_derived();
    assert_eq!(value.get(), 4);
    assert_eq!(runs.get(), before + 1);
    assert!(!source.set_if_changed(2));
    SignalRuntime::settle_derived();
    assert_eq!(runs.get(), before + 1);
}
#[test]
fn existing_unconditional_update_remains_unconditional() {
    let source = Signal::new(1);
    let observer = observe(&source);
    source.update(|_| {});
    assert!(observer.is_dirty());
}
#[test]
fn panic_skips_writeback_and_preserves_independent_queued_events() {
    let source = Signal::new(1);
    let event = Event::<i32>::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let output = seen.clone();
    let _sub = event.subscribe(move |v: &i32| output.borrow_mut().push(*v));
    let result = catch_unwind(AssertUnwindSafe(|| {
        source.update_if_changed(|n| {
            *n = 7;
            event.fire(9);
            panic!("stop")
        })
    }));
    assert!(result.is_err());
    assert_eq!(source.peek(), 1);
    assert!(seen.borrow().is_empty());
    SignalRuntime::flush();
    assert_eq!(*seen.borrow(), vec![9]);
}
#[test]
fn unchanged_snapshot_preserves_nested_self_write() {
    let source = Signal::new(1);
    assert!(!source.update_if_changed(|_| source.set(2)));
    assert_eq!(source.peek(), 2);
}
#[test]
fn changed_snapshot_overrides_nested_write_but_equal_current_value_deduplicates() {
    let source = Signal::new(1);
    let observer = observe(&source);
    let revision = observer.revision();
    assert!(source.update_if_changed(|n| {
        source.set(2);
        *n = 3
    }));
    assert_eq!(source.peek(), 3);
    assert_eq!(observer.revision(), revision + 2);
    let revision = observer.revision();
    assert!(!source.update_if_changed(|n| {
        source.set(4);
        *n = 4
    }));
    assert_eq!(source.peek(), 4);
    assert_eq!(observer.revision(), revision + 1);
}
#[test]
fn generic_non_debug_values_use_the_same_write_path() {
    #[derive(Clone, PartialEq)]
    struct Value(u32);
    let source = Signal::new(Value(1));
    let observer = observe(&source);
    assert!(source.set_if_changed(Value(2)));
    assert!(observer.is_dirty());
    assert_eq!(source.peek().0, 2);
}
#[test]
fn equality_can_read_other_signals_without_borrow_conflict() {
    #[derive(Clone)]
    struct Value {
        number: u32,
        read: Signal<u32>,
    }
    impl PartialEq for Value {
        fn eq(&self, other: &Self) -> bool {
            let _ = self.read.peek();
            self.number == other.number
        }
    }
    let read = Signal::new(7);
    let source = Signal::new_shared_payload(Value {
        number: 1,
        read: read.clone(),
    });
    assert!(source.set_if_changed(Value { number: 2, read }));
}
