//! `effect` is one call owned by its scope; `guarded_effect` is the named
//! early-dispose door. Same shape as `Event::listen` / `Event::subscribe`.
use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{
    derived, effect, guarded_effect, guarded_root_effect, root_effect, Signal, SignalRuntime,
    SignalScope,
};
use openapp_test_worker::on_main;

fn counting(source: &Signal<i32>, runs: &Rc<Cell<u32>>) -> impl Fn() + 'static {
    let (source, runs) = (source.clone(), runs.clone());
    move || {
        let _ = source.get();
        runs.set(runs.get() + 1);
    }
}

/// (a) A plain statement keeps the effect: it runs at registration and again
/// after a dependency write, with nothing to hold.
#[test]
fn a_plain_effect_statement_survives_and_runs_again() {
    on_main(|| {
        let source = Signal::new(0);
        let runs = Rc::new(Cell::new(0));
        let scope = SignalScope::new();
        scope.run(|| effect(counting(&source, &runs)));
        assert_eq!(runs.get(), 1, "the registration run");
        source.set(1);
        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            2,
            "the statement form must not dispose the effect"
        );
        drop(scope);
    });
}

/// (b) The plain form ends with the scope it is made in.
#[test]
fn a_plain_effect_dies_with_its_scope() {
    on_main(|| {
        SignalRuntime::flush();
        let base = SignalRuntime::effect_count();
        let source = Signal::new(0);
        let runs = Rc::new(Cell::new(0));
        let scope = SignalScope::new();
        scope.run(|| effect(counting(&source, &runs)));
        assert_eq!(SignalRuntime::effect_count(), base + 1);
        drop(scope);
        source.set(1);
        SignalRuntime::flush();
        assert_eq!(runs.get(), 1, "no run after the scope dropped");
        assert_eq!(SignalRuntime::effect_count(), base);
    });
}

/// (c) The guarded form disposes when its guard drops, before its scope does;
/// the root pair reads the same way.
#[test]
fn a_guarded_effect_disposes_when_its_guard_drops() {
    on_main(|| {
        SignalRuntime::flush();
        let base = SignalRuntime::effect_count();
        let source = Signal::new(0);
        let runs = Rc::new(Cell::new(0));
        let scope = SignalScope::new();
        let guard = scope.run(|| guarded_effect(counting(&source, &runs)));
        let root_guard = guarded_root_effect(counting(&source, &runs));
        assert_eq!(runs.get(), 2);
        drop(guard);
        drop(root_guard);
        source.set(1);
        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            2,
            "neither guarded effect runs after its guard drops"
        );
        assert_eq!(
            SignalRuntime::effect_count(),
            base,
            "scope still alive, effects gone"
        );

        // The handle-less root form outlives every droppable scope.
        let rooted = Rc::new(Cell::new(0));
        let inner = SignalScope::new();
        inner.run(|| root_effect(counting(&source, &rooted)));
        drop(inner);
        source.set(2);
        SignalRuntime::flush();
        assert_eq!(
            rooted.get(),
            2,
            "root_effect is not swept by the scope it was made in"
        );
        drop(scope);
    });
}

/// (d) A plain effect whose resolved scope is already gone (made inside a
/// derived that outlived its registering scope) has no owner to hand it to:
/// it runs its registration run and is disposed — never an immortal effect.
#[test]
fn a_plain_effect_in_an_already_dropped_scope_is_disposed_not_leaked() {
    on_main(|| {
        SignalRuntime::flush();
        let base = SignalRuntime::effect_count();
        let runs = Rc::new(Cell::new(0));
        let tick = Signal::new(0);
        {
            let source = Signal::new(0_i32);
            let registering = SignalScope::new();
            let d = registering.run(|| {
                let (source, runs, tick) = (source.clone(), runs.clone(), tick.clone());
                derived(move || {
                    let v = source.get();
                    if v > 0 {
                        effect(counting(&tick, &runs));
                    }
                    v
                })
            });
            drop(registering);
            for i in 1..=4 {
                source.set(i);
                SignalRuntime::flush();
                let _ = d.get();
            }
            assert_eq!(runs.get(), 4, "each mint still runs its registration run");
            tick.set(1);
            SignalRuntime::flush();
            assert_eq!(runs.get(), 4, "none of them survives to run again");
            drop(d);
        }
        SignalRuntime::flush();
        assert_eq!(
            SignalRuntime::effect_count(),
            base,
            "no immortal effect left behind"
        );
    });
}
