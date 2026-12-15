//! A listener runs in the scope it was registered in, wherever the event is
//! fired from: an `effect` or a nested `listen` made inside the handler
//! belongs to that scope, lives until it drops, and is made again by every
//! payload.
use openapp_signals::{effect, Event, Signal, SignalRuntime, SignalScope};
use openapp_test_worker::on_main;
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn an_effect_made_in_a_handler_belongs_to_the_listeners_scope() {
    on_main(|| {
        let event: Event<()> = Event::new();
        let source = Signal::new(0);
        let runs = Rc::new(Cell::new(0));
        let listening = SignalScope::new();
        listening.run(|| {
            let (source, runs) = (source.clone(), runs.clone());
            event.listen(move |_| {
                let (source, runs) = (source.clone(), runs.clone());
                effect(move || {
                    let _ = source.get();
                    runs.set(runs.get() + 1);
                });
            });
        });

        // Fired from another scope, which is then dropped.
        let firing = SignalScope::new();
        firing.run(|| event.fire(()));
        SignalRuntime::flush();
        assert_eq!(runs.get(), 1, "the nested effect ran once");
        drop(firing);
        source.set(1);
        SignalRuntime::flush();
        assert_eq!(runs.get(), 2, "the firing scope did not own it");

        // Every payload makes another one; nothing ends the earlier ones.
        event.fire(());
        SignalRuntime::flush();
        assert_eq!(runs.get(), 3);
        source.set(2);
        SignalRuntime::flush();
        assert_eq!(runs.get(), 5, "two nested effects are live");

        drop(listening);
        source.set(3);
        SignalRuntime::flush();
        assert_eq!(runs.get(), 5, "the listener's scope owned them");
    });
}

#[test]
fn a_listener_made_in_a_handler_belongs_to_the_outer_listeners_scope() {
    on_main(|| {
        let outer: Event<()> = Event::new();
        let inner: Event<()> = Event::new();
        let heard = Rc::new(Cell::new(0));
        let listening = SignalScope::new();
        listening.run(|| {
            let (inner, heard) = (inner.clone(), heard.clone());
            outer.listen(move |_| {
                let heard = heard.clone();
                inner.listen(move |_| heard.set(heard.get() + 1));
            });
        });
        outer.fire(());
        SignalRuntime::flush();
        inner.fire(());
        SignalRuntime::flush();
        assert_eq!(heard.get(), 1);
        drop(listening);
        inner.fire(());
        SignalRuntime::flush();
        assert_eq!(heard.get(), 1, "it ended with the outer listener's scope");
    });
}
