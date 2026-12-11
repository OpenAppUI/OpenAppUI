//! SPEC WITNESS — Reactivity core / Gap F (W7): a constant (zero-dep)
//! `derived(|| 42)` reads no signal, so its dep set is empty and no source
//! write can ever mark it dirty; a downstream effect that reads it stays
//! at the registration value across unrelated writes.
//!
//! # Property
//!
//! `k = derived(|| 42)`. Its registration run reads no signal, so its
//! `deps` vec is empty (`src/derived.rs:107-115` records the dep set on
//! the tracked run; with no `.get()` inside, nothing is recorded). With an
//! empty dep set, no `enqueue_write` (`src/graph.rs:218-230`) can ever
//! land it on a subscriber list, so it never recomputes. A downstream
//! effect reading `k.get()` therefore observes a fixed `[42]` forever,
//! even after an UNRELATED `Signal::set` + flush.
//!
//! # Band-aid immunity (AP#15)
//!
//! Observable #1: the downstream effect's ordered `Rc<RefCell<Vec<i32>>>`
//! stays exactly `[42]` after an unrelated write + flush. Observable #2
//! (the load-bearing control): a SEPARATE effect on the unrelated signal
//! DOES fire on that same flush — proving the flush actually ran and the
//! `[42]`-frozen result is "no dep edge", not "nothing flushed". Without
//! the control, a dead-flush could pass the `[42]` assert trivially.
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
fn constant_derived_never_refires_across_unrelated_writes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Constant derived — reads no signal, empty dep set.
            let k = derived(|| 42_i32);
            // Unrelated signal — the control's source.
            let unrelated = Signal::new(0_i32);

            let seen: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let _k_eff = guarded_effect({
                let k = k.clone();
                move || {
                    seen_eff.borrow_mut().push(k.get());
                }
            });

            // CONTROL effect: subscribes the unrelated signal.
            let control_fires = Rc::new(RefCell::new(Vec::<i32>::new()));
            let cf = Rc::clone(&control_fires);
            let _control_eff = guarded_effect({
                let unrelated = unrelated.clone();
                move || {
                    cf.borrow_mut().push(unrelated.get());
                }
            });

            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![42],
                "registration: the constant-derived effect observes 42"
            );
            seen.borrow_mut().clear();
            control_fires.borrow_mut().clear();

            // ── Unrelated write + flush. ──
            unrelated.set(7);
            SignalRuntime::flush();

            // The constant derived's effect must NOT have re-fired.
            assert!(
                seen.borrow().is_empty(),
                "W7: derived(|| 42) has an EMPTY dep set, so no source write \
                 can mark it dirty; an unrelated write must NOT recompute it \
                 nor re-fire its downstream effect. The effect's log must \
                 stay empty after the unrelated write, observed {:?}",
                *seen.borrow()
            );

            // CONTROL: the flush DID run — the unrelated effect fired.
            assert_eq!(
                *control_fires.borrow(),
                vec![7],
                "control: the unrelated signal's effect MUST fire on the \
                 same flush (proving the flush ran and the [42]-frozen \
                 result is a missing dep edge, not a dead flush); observed \
                 {:?}",
                *control_fires.borrow()
            );

            // A second unrelated write keeps the constant frozen.
            unrelated.set(99);
            SignalRuntime::flush();
            assert!(
                seen.borrow().is_empty(),
                "W7: constant derived stays frozen across repeated unrelated \
                 writes, observed {:?}",
                *seen.borrow()
            );
            assert_eq!(
                k.peek(),
                42,
                "W7: the constant derived's value is always 42"
            );
        });
    });
}
