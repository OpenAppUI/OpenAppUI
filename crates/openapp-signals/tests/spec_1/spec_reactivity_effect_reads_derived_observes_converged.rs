//! SPEC WITNESS — Reactivity core / Gap H (W9): an effect that reads a
//! derived built from `a` observes the derived's CONVERGED value on every
//! re-fire — the derived recomputes BEFORE the effect runs
//! (`flush_graph` runs the dirty derived layer to a fixed point at
//! `src/graph.rs:371-417` THEN the dirty effects at `:419-447`).
//!
//! # Property
//!
//! `a = Signal::new(...)`, `tripled = derived(|| a.get() * 3)`. An effect
//! reads `tripled.get()` and records it. On every `a.set` + flush, the
//! value the effect observes must be a genuine `3 * a` for the CURRENT
//! `a` — never a stale pre-recompute value. This is the
//! derived-before-effect ordering: if the effect ran before the derived
//! converged, it would observe the old `tripled` value (a torn read).
//!
//! # Band-aid immunity (AP#15)
//!
//! Observable is the ordered `Rc<RefCell<Vec<(i32, i32)>>>` of
//! `(a_at_fire, observed_tripled)` pairs. We assert VALUE COHERENCE —
//! every recorded `observed_tripled == 3 * a_at_fire` — not a fire count
//! and not an ordering of effects. A flush that ran the effect before the
//! derived converged would record a pair where `observed != 3*a`, failing
//! the coherence check. The `a_at_fire` is read via `.peek()` so the pair
//! captures the true source value at observe-time without perturbing deps.
//!
//! # Classification: GREEN-coverage (no src change).
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn effect_reading_derived_observes_converged_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(1_i32);
            let tripled = derived({
                let a = a.clone();
                move || a.get() * 3
            });

            // Records (a_at_fire, observed_tripled) on each effect run.
            let pairs: Rc<RefCell<Vec<(i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));
            let pairs_eff = Rc::clone(&pairs);
            let _eff = guarded_effect({
                let a = a.clone();
                let tripled = tripled.clone();
                move || {
                    // `.get()` on the derived → subscribes + reads the
                    // converged output. `.peek()` on `a` → snapshot the source
                    // without adding a second dep.
                    let observed = tripled.get();
                    // PEEK-IN-SCOPE-OK: snapshots the source `a` without adding a second dep (effect subscribes only to the derived)
                    let a_now = a.peek();
                    pairs_eff.borrow_mut().push((a_now, observed));
                }
            });

            SignalRuntime::flush();

            // Drive several writes; each flush must leave a coherent pair.
            for v in [2, 7, -4, 10, 0] {
                a.set(v);
                SignalRuntime::flush();
            }

            let log = pairs.borrow().clone();
            assert!(!log.is_empty(), "the effect must have fired at least once");
            for (i, (a_at_fire, observed)) in log.iter().enumerate() {
                assert_eq!(
                    *observed,
                    3 * a_at_fire,
                    "W9: at effect-fire #{} the effect observed tripled={} \
                     while a={}, but the derived must be CONVERGED before \
                     the effect runs (graph.rs:371-447 — derived layer to \
                     fixpoint, THEN effects), so observed must equal 3*a={}. \
                     A mismatch is a torn read (effect ran before the \
                     derived recomputed). Full log: {:?}",
                    i,
                    observed,
                    a_at_fire,
                    3 * a_at_fire,
                    log
                );
            }

            // Final convergence is independent of the effect log.
            assert_eq!(tripled.peek(), 0, "final derived value: 3 * 0 = 0");
        });
    });
}
