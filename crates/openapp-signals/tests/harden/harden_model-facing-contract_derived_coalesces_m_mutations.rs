//! W2 — Model-facing integration contract: a `derived` coalescer + the
//! PartialEq memoization gate.
//!
//! Same frame-batching shape as W1, but the downstream is a `derived`
//! (which requires `T: Clone + PartialEq + 'static`, derived.rs:43). A
//! SECOND effect subscribes to the derived's OUTPUT. The contract a model
//! author relies on:
//!
//!   - M intra-frame writes that NET to the same final derived value =>
//!     the derived recomputes once, the `==` memo gate
//!     (`write_derived_memoized`, signal.rs:455-483, compare at 470)
//!     suppresses the write-back, and the downstream effect fires ZERO
//!     additional times.
//!   - M intra-frame writes that NET to a CHANGED derived value => the
//!     downstream effect fires EXACTLY ONCE.
//!
//! This distinguishes the memoization gate from raw enqueue: W1 pins
//! "effect fires once per flushed epoch bump"; W2 pins "derived suppresses
//! the downstream entirely when the value is unchanged."
//!
//! Band-aid immunity: the observable is an `Rc<RefCell<Vec<i32>>>` the
//! second (downstream) effect pushes the derived's value into. We assert
//! on the Vec contents (real notification record), never a bool/return.
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// The model state is a `Signal<i32>`; the derived is `model * 0` PLUS a
/// caller-chosen final delta, so the test controls whether the NET value
/// changes across the frame. `deltas` are applied in order via `set`; the
/// derived reads `model`. Returns the ordered log of derived values the
/// downstream effect observed across the single post-batch flush.
fn derived_coalesce_trial(initial: i32, deltas: &[i32]) -> Vec<i32> {
    let scope = SignalScope::new();
    scope.run(|| {
        let model = Signal::new(initial);

        // Derived mirrors `model` (PartialEq element path). The memo gate
        // compares the recomputed value with `==`.
        let mirror = derived({
            let model = model.clone();
            move || model.get()
        });

        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let log_eff = Rc::clone(&log);
        // SECOND effect subscribes to the DERIVED's output. It fires only
        // when `write_derived_memoized` actually wrote a changed value
        // (the memo gate at signal.rs:470 is what suppresses it).
        let _down = guarded_effect(move || {
            let v = mirror.get();
            log_eff.borrow_mut().push(v);
        });

        // Clear the registration-run push so we count only flush-driven
        // re-runs from the batch below.
        log.borrow_mut().clear();

        // The model emits M writes in ONE frame. NO flush between.
        for &d in deltas {
            let prev = model.peek();
            model.set(prev + d);
        }

        // ONE flush for the whole frame.
        SignalRuntime::flush();

        log.borrow().clone()
    })
}

/// M intra-frame writes that NET to the SAME final value (deltas sum to 0)
/// => derived recomputes to an unchanged value => the memo gate suppresses
/// the write-back => the downstream effect fires ZERO times.
#[test]
fn derived_net_unchanged_suppresses_downstream() {
    // +5, -3, -2 => net 0; final model == initial.
    let log = on_main(|| derived_coalesce_trial(10, &[5, -3, -2]));
    assert!(
        log.is_empty(),
        "downstream effect must NOT fire when the derived's net value is \
         unchanged across the frame (memo gate signal.rs:470); observed \
         {:?}",
        log
    );
}

/// M intra-frame writes that NET to a CHANGED value => derived recomputes
/// to a new value => the downstream effect fires EXACTLY ONCE, observing
/// the final coalesced value.
#[test]
fn derived_net_changed_fires_downstream_once() {
    // +5, -3, +1 => net +3; final model == 13.
    let log = on_main(|| derived_coalesce_trial(10, &[5, -3, 1]));
    assert_eq!(
        log.len(),
        1,
        "downstream effect must fire EXACTLY once for a net-changed \
         batched frame; observed {:?}",
        log
    );
    assert_eq!(
        log[0], 13,
        "downstream must observe the final coalesced derived value (13)"
    );
}

/// Many tiny oscillations that net to a change of exactly +1: still one
/// downstream fire, not one-per-write. Pins that batching beats the count
/// of intra-frame writes.
#[test]
fn derived_many_oscillations_net_plus_one_fires_once() {
    // +1,-1,+1,-1,+1,-1,+1 => net +1.
    let log = on_main(|| derived_coalesce_trial(0, &[1, -1, 1, -1, 1, -1, 1]));
    assert_eq!(
        log.len(),
        1,
        "7 oscillating writes netting +1 must coalesce to ONE downstream \
         fire; observed {:?}",
        log
    );
    assert_eq!(log[0], 1, "final coalesced derived value must be 1");
}
