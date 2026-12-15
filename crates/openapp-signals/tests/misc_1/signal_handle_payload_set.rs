//! A signal whose value carries a signal handle is written with the plain
//! `set`: the handles are `Debug` (they print their identity and read no
//! value), so the value-carrying path applies without `SignalSetFallback`.
use openapp_signals::{derived, effect, ReadSignal, Signal, SignalRuntime, SignalScope};
use openapp_test_worker::on_main;
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn a_signal_of_an_optional_read_signal_is_set_plainly() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(2);
            let doubled: ReadSignal<i32> = derived({
                let source = source.clone();
                move || source.get() * 2
            });
            let active: Signal<Option<ReadSignal<i32>>> = Signal::new_shared_payload(None);
            active.set(Some(doubled.clone()));
            SignalRuntime::flush();
            assert_eq!(active.peek().map(|s| s.get()), Some(4));

            let nested: Signal<Option<Signal<i32>>> = Signal::new_shared_payload(None);
            nested.set(Some(source.clone()));
            SignalRuntime::flush();
            assert_eq!(nested.peek().map(|s| s.peek()), Some(2));
        });
    });
}

#[test]
fn formatting_a_handle_names_the_cell_and_tracks_nothing() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(7);
            let read = source.read_only();
            assert_eq!(
                format!("{read:?}"),
                format!("ReadSignal({})", source.id().as_u64())
            );
            assert_eq!(
                format!("{source:?}"),
                format!("Signal({})", source.id().as_u64())
            );

            let runs = Rc::new(Cell::new(0));
            effect({
                let (read, runs) = (read.clone(), runs.clone());
                move || {
                    let _ = format!("{read:?}");
                    runs.set(runs.get() + 1);
                }
            });
            source.set(8);
            SignalRuntime::flush();
            assert_eq!(runs.get(), 1, "formatting a handle is not a read");
        });
    });
}
