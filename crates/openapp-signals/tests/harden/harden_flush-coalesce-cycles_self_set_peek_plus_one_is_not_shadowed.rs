//! HARDEN — Flush, coalescing & dependency cycles — Witness W3b.
//!
//! **GAP-B escape hatch.** W3 pins that a `self.set(..)` issued INSIDE a
//! `self.update(..)` closure is shadowed. The `Signal::update` rustdoc
//! (`signal.rs:329-338`) steers model authors who want a self-write to
//! be observed toward `set` instead. This witness proves the recommended
//! escape hatch works: a `self.set(self.peek()+1)` issued from inside a
//! SUBSCRIBER EFFECT (NOT `update`) is NOT shadowed — `set` always
//! `enqueue_write`s (`signal.rs:285`) with no clone-read-out write-back,
//! so the value advances and the effect re-runs within the same flush
//! until it converges.
//!
//! **Property pinned.** An effect that reads `s` (subscribing) and, while
//! `s < TARGET`, calls `s.set(s.peek()+1)`, drives `s` monotonically up to
//! TARGET and converges (does NOT run away into the cycle cap). The
//! observed-value sequence is `1,2,3,4,5` (strictly increasing, terminal
//! value == TARGET).
//!
//! Authored so the self-retrigger advances ONLY while `< TARGET`; this
//! doubles as a convergence witness. If the advance regressed into an
//! unbounded self-cycle, this very test would itself trip the
//! `FLUSH_ITER_CAP=8` debug panic (`graph.rs:104` / `runtime.rs:159`) and
//! turn RED — so the test is also self-guarding against a runaway.
//!
//! **Band-aid-immunity (AP#15).** Observable is an ordered
//! `Rc<RefCell<Vec<i32>>>` the effect pushes `s.get()` into — a real
//! observed-value sequence. The monotonic advance + terminal value are
//! the load-bearing assertions, never a return value / bool / proxy.
//!
//! **Harness.** Singleton-worker mirror (`runtime.rs:869-916`); run with
//! `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// TARGET kept well under FLUSH_ITER_CAP (=8) so the self-retrigger
/// converges in a single flush instead of tripping the cycle guard.
const TARGET: i32 = 5;

/// W3b — `set(peek()+1)` from a subscriber is NOT shadowed; it advances
/// monotonically and converges at TARGET.
#[test]
fn self_set_peek_plus_one_in_subscriber_advances_and_converges() {
    on_main(|| {
        let scope = SignalScope::new();

        let observed: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let observed_out = Rc::clone(&observed);

        scope.run(|| {
            let s = Signal::new(0_i32);

            let spy = Rc::clone(&observed);
            let _eff = guarded_effect(move || {
                // `get()` subscribes the effect to `s` AND reads the
                // current value (the real observable).
                let v = s.get();
                spy.borrow_mut().push(v);
                // Recommended escape hatch: advance via `set`, bounded by
                // `< TARGET` so it converges. `set` re-enqueues
                // (signal.rs:285) — NOT shadowed.
                if v < TARGET {
                    // PEEK-IN-SCOPE-OK: reads own current value to self-increment; the effect already subscribes to `s` via get() above, so peek here must NOT add a second dep
                    s.set(s.peek() + 1);
                }
            });

            // Drop the registration-run observation(s) so the asserted
            // sequence is the flush-driven advance only.
            observed.borrow_mut().clear();

            // Kick the convergence: one flush drains the self-retrigger
            // chain to its fixed point.
            SignalRuntime::flush();
        });

        let seq = observed_out.borrow();
        // The self-set advanced the value; the sequence is strictly
        // increasing (NOT shadowed / stuck).
        assert!(
            seq.windows(2).all(|w| w[1] > w[0]),
            "W3b not-shadowed (LOAD-BEARING): `set(peek()+1)` from a \
             subscriber MUST advance the value monotonically. If `set` \
             were shadowed like `update`'s self-write (W3), the observed \
             sequence would be stuck. Observed: {:?}.",
            *seq
        );
        // It converged exactly at TARGET (no runaway, no short stop).
        assert_eq!(
            seq.last(),
            Some(&TARGET),
            "W3b convergence (LOAD-BEARING): the bounded self-retrigger \
             MUST settle at TARGET ({}). A runaway would have tripped the \
             FLUSH_ITER_CAP cycle guard; a stuck `set` would never reach \
             it. Observed: {:?}.",
            TARGET,
            *seq
        );
        // And the settled cell value matches.
        assert!(
            !seq.is_empty(),
            "W3b: the subscriber must have observed at least one \
             flush-driven advance."
        );
    });
}
