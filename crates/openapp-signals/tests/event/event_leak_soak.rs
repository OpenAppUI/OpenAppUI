//! WITNESS — `Event<T>` leak soak (contract 8).
//!
//! Churning events + subscriptions + fires must leave the graph flat: the
//! backing signal nodes and the subscriber effect cells are all reclaimed once
//! the handles drop and the graveyard drains. A leaked backing cell or a
//! leaked subscriber effect would make `signal_count` / `effect_count` climb
//! monotonically across iterations.
//!
//! Scales by `OPENAPP_STRESS_DIVISOR` (workspace default 10; `--full` = 1).

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{Event, SignalRuntime, SignalScope};

use crate::common::{on_main, scaled};

#[test]
fn churning_events_and_subscriptions_leaves_the_graph_flat() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Quiesce, then take the baseline.
            SignalRuntime::flush();
            SignalRuntime::drain_graveyard();
            let base_signals = SignalRuntime::signal_count();
            let base_effects = SignalRuntime::effect_count();

            let iters = scaled(300);
            for i in 0..iters {
                let ev = Event::<i32>::new();
                let hits = Rc::new(Cell::new(0));

                // A handful of subscribers via handles.
                let mut subs = Vec::new();
                for _ in 0..3 {
                    let hits = Rc::clone(&hits);
                    subs.push(ev.subscribe(move |n: &i32| hits.set(hits.get() + n)));
                }
                // Plus one persisted (scope-owned) subscriber to exercise the
                // scope-sweep reclaim path within a nested scope.
                let nested = SignalScope::new();
                nested.run(|| {
                    let hits = Rc::clone(&hits);
                    ev.listen(move |n: &i32| hits.set(hits.get() + n));
                });
                assert_eq!(ev.subscriber_count(), 4);

                ev.fire(1);
                ev.fire(1);
                SignalRuntime::flush();
                assert_eq!(hits.get(), 8, "4 subscribers * 2 fires");

                // Drop everything: handles, the nested scope, the event.
                drop(subs);
                drop(nested);
                drop(ev);
                SignalRuntime::flush();
                SignalRuntime::drain_graveyard();

                // Counts return to baseline EVERY iteration — bounded, not
                // merely non-growing at the end.
                assert_eq!(
                    SignalRuntime::signal_count(),
                    base_signals,
                    "iteration {i}: backing signal node leaked"
                );
                assert_eq!(
                    SignalRuntime::effect_count(),
                    base_effects,
                    "iteration {i}: subscriber effect cell leaked"
                );
            }
        });
    });
}
