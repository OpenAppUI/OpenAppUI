//! SPEC WITNESS — Reactivity core / Gap D (W5): dropping one
//! `EffectHandle` mid-graph unsubscribes its source edge (it stops
//! re-firing) while a SIBLING effect subscribed to the SAME signal keeps
//! firing — and the runtime leaves no orphan dirty work behind.
//!
//! # Property
//!
//! Two effects both read `a`. Dropping effect-1's `EffectHandle` invokes
//! `EffectHandle::drop` → `dispose_computation` (`src/effect.rs:96-108`,
//! `src/graph.rs:623-637`), which removes the computation AND
//! `retain`s it out of `a.subscribers`. After the drop:
//!   - a write to `a` must NOT advance the dropped effect's counter
//!     (its edge is gone), AND
//!   - the sibling effect (still subscribed) MUST keep firing on each
//!     `a.set` — proving the disposal surgically removed only the dropped
//!     effect's edge, not the whole subscriber list.
//! Finally `SignalRuntime::has_pending()` must be `false` after the flush
//! — the disposal left no orphaned dirty signal or dangling dirty comp.
//!
//! # Band-aid immunity (AP#15)
//!
//! Two independent `Rc<Cell<u64>>` counters. The dropped effect's counter
//! is FROZEN at its pre-drop value across subsequent writes; the sibling's
//! counter ADVANCES. The frozen-vs-advancing contrast on the SAME source
//! write rules out "the flush stopped running" (the sibling proves it
//! ran). `has_pending()` reads the framework's real whole-graph
//! pending-work channel (`runtime.rs:199`), not a test-local flag.
//!
//! # Classification: GREEN-coverage (no src change). Disposal +
//! subscriber `retain` are already wired.
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn dropping_one_effect_handle_unsubscribes_source_sibling_survives() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);

            let dropped_fires = Rc::new(Cell::new(0_u64));
            let sibling_fires = Rc::new(Cell::new(0_u64));

            let df = Rc::clone(&dropped_fires);
            let eff_to_drop = guarded_effect({
                let a = a.clone();
                move || {
                    let _ = a.get();
                    df.set(df.get() + 1);
                }
            });

            let sf = Rc::clone(&sibling_fires);
            let _eff_sibling = guarded_effect({
                let a = a.clone();
                move || {
                    let _ = a.get();
                    sf.set(sf.get() + 1);
                }
            });

            SignalRuntime::flush();
            dropped_fires.set(0);
            sibling_fires.set(0);

            // ── CONTROL: both effects subscribe `a`; one write fires both. ──
            a.set(1);
            SignalRuntime::flush();
            assert_eq!(
                dropped_fires.get(),
                1,
                "control: effect-to-drop is subscribed; a.set must fire it \
                 once, observed {}",
                dropped_fires.get()
            );
            assert_eq!(
                sibling_fires.get(),
                1,
                "control: sibling is subscribed; a.set must fire it once, \
                 observed {}",
                sibling_fires.get()
            );
            assert!(
                !SignalRuntime::has_pending(),
                "post-flush the graph must be quiescent (control)"
            );

            // ── Drop the first effect's handle → dispose + unsubscribe. ──
            drop(eff_to_drop);
            dropped_fires.set(0);
            sibling_fires.set(0);

            // ── Writes after disposal: dropped effect frozen, sibling
            //    advances. ──
            a.set(2);
            SignalRuntime::flush();
            assert_eq!(
                dropped_fires.get(),
                0,
                "W5: after dropping its EffectHandle the disposal must have \
                 retained the dropped effect out of a.subscribers \
                 (graph.rs:623-637); a.set must NOT re-fire it — observed \
                 {} fire(s), indicating the source edge was not removed.",
                dropped_fires.get()
            );
            assert_eq!(
                sibling_fires.get(),
                1,
                "W5: the sibling effect on the SAME signal must keep firing \
                 — disposal must remove ONLY the dropped effect's edge, not \
                 the whole subscriber list; observed {}",
                sibling_fires.get()
            );

            // ── No orphan dirty work: the whole-graph pending channel is
            //    clear after the flush. ──
            assert!(
                !SignalRuntime::has_pending(),
                "W5: after the post-disposal flush has_pending() must be \
                 false — disposing an effect must not leave an orphaned \
                 dirty signal or a dangling dirty computation \
                 (runtime.rs:199)"
            );

            // A second write keeps the sibling alive (no regression).
            a.set(3);
            SignalRuntime::flush();
            assert_eq!(
                dropped_fires.get(),
                0,
                "W5: dropped effect stays frozen across further writes, \
                 observed {}",
                dropped_fires.get()
            );
            assert_eq!(
                sibling_fires.get(),
                2,
                "W5: sibling advances on every write, observed {}",
                sibling_fires.get()
            );
        });
    });
}
