//! HARDENING WITNESS — Reactivity core / §4.2: `Signal::update` with an
//! EMPTY no-op closure (`|_| {}`) STILL notifies subscribers — the dirty
//! enqueue on the source write path is **unconditional**.
//!
//! # Property
//!
//! `Signal::update` (`src/signal.rs:373`) runs the user closure, then
//! ALWAYS writes the value back and calls `Graph::enqueue_write`
//! (`src/signal.rs:439-440`) — there is NO value-equality memo guarding
//! that enqueue. So a `a.update(|_| {})` that leaves the value
//! byte-identical still re-fires every directly-subscribed effect on the
//! next flush. Two no-op updates ⇒ two re-fires.
//!
//! This pins §4.2: "the dirty enqueue is **unconditional** — a no-op
//! closure still notifies subscribers." It is the `update`-path sibling of
//! the `set`-of-equal-value witness
//! (`harden_reactivity-core_source_set_equal_value_still_refires.rs`): both
//! prove the SOURCE write has no memo.
//!
//! # The documented memo asymmetry (§4.2)
//!
//! Source writes (`set` / `update`) are NEVER memoized. Only a *derived*'s
//! recompute is memoized: when a derived's recomputed output compares equal
//! to its prior value, propagation stops (S4-G4). The asymmetry is
//! load-bearing — a model author relies on a source write always firing,
//! and on an equal derived recompute never firing.
//!
//! # Band-aid immunity (AP#15)
//!
//! The closure is a GENUINELY EMPTY `|_| {}` — the value is left unchanged
//! (5 stays 5, byte-identical). Therefore the ONLY thing that can make the
//! subscribed effect re-fire is the UNCONDITIONAL dirty-enqueue on the
//! update path (`signal.rs` update → `enqueue_write`). A hypothetical
//! value-equality memo bolted onto `update` would suppress the
//! notification and break the `count == 1` / `count == 2` asserts — so a
//! band-aid that "optimizes away no-op writes" cannot pass this witness.
//!
//! Observables: an `Rc<Cell<u64>>` counter the subscribed effect bumps on
//! every re-run (a real effect-mutated cell, not a return value or flag).
//! The CONTROL — a `update(|v| *v += 1)` that DOES mutate — re-fires the
//! effect AND is reflected by `a.peek()`, proving the effect is not dead
//! and that `update`'s write-back path actually persists mutations.
//!
//! # Classification: GREEN-expected (closes a §4.2 coverage gap; the code
//! is already correct — this is not a bug witness).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn update_noop_closure_still_notifies_subscriber() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(5_i32);

            // An effect subscribed DIRECTLY to the source `a`.
            let fires = Rc::new(Cell::new(0_u64));
            let fires_eff = Rc::clone(&fires);
            let _eff = guarded_effect({
                let a = a.clone();
                move || {
                    let _ = a.get();
                    fires_eff.set(fires_eff.get() + 1);
                }
            });

            // Drain the registration run, then reset the counter so we
            // measure only update-driven re-fires from here.
            SignalRuntime::flush();
            fires.set(0);

            // ── First EMPTY no-op update: value left byte-identical. ──
            a.update(|_| {});
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "§4.2: a.update(|_| {{}}) leaves the value unchanged (5→5), \
                 so the ONLY thing that can re-fire the subscriber is the \
                 UNCONDITIONAL dirty-enqueue (signal.rs:439-440 write-back + \
                 enqueue_write, NO value-equality memo); expected exactly 1 \
                 re-fire, observed {}",
                fires.get()
            );

            // ── Second EMPTY no-op update: each unconditional enqueue is a \
            //    fresh notification. ──
            a.update(|_| {});
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                2,
                "§4.2: a SECOND no-op update must notify again — each \
                 unconditional enqueue re-fires the subscriber independently \
                 (a value-equality memo on `update` would have suppressed \
                 this and frozen the count at 1); expected 2, observed {}",
                fires.get()
            );

            // ── CONTROL: a MUTATING update must re-fire once more AND the
            //    write-back must persist, proving the effect above is not a
            //    dead effect and that `update` actually writes back. ──
            a.update(|v| *v += 1);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                3,
                "control: a value-changing update (5→6) must re-fire the \
                 subscribed effect exactly once more — proves the no-op \
                 fires above are not a dead-effect artifact; expected 3, \
                 observed {}",
                fires.get()
            );
            assert_eq!(
                a.peek(),
                6,
                "control: `update`'s write-back path must persist the \
                 mutation — after update(|v| *v += 1) on an initial 5, \
                 a.peek() must read 6, observed {}",
                a.peek()
            );
        });
    });
}
