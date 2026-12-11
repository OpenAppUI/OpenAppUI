//! HARDEN — Flush, coalescing & dependency cycles — Witness W7.
//!
//! **GAP-E: the lazy-not-synchronous contract is unpinned.** `Signal::set`
//! is documented lazy: "Subscribers run on the next flush, not
//! synchronously" (`signal.rs:241-243`). The write goes onto
//! `dirty_signals` (`graph.rs:213-216`) and is drained only inside
//! `flush_graph` (`graph.rs:340-345`). No existing test pins the explicit
//! "a set with no intervening flush does NOT fire subscribers" direction
//! — diamond / effect-dependency always flush right after each set.
//!
//! **Property pinned.** After `s.set(x)` with NO flush, the subscriber
//! effect has NOT run (its observed-value Vec is unchanged from baseline);
//! the very next `flush()` fires it exactly once with value `x`.
//!
//! **Band-aid-immunity (AP#15).** Observable is an ordered
//! `Rc<RefCell<Vec<i32>>>` the effect pushes `s.get()` into. Length-before
//! vs length-after is the load-bearing observable — a real run record,
//! never a return value / bool / `has_pending` proxy.
//!
//! **Harness.** Singleton-worker mirror (`runtime.rs:869-916`); run with
//! `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W7 — a `set` with no intervening flush does not fire subscribers; the
/// next flush fires them exactly once.
#[test]
fn set_without_flush_is_invisible_until_flush() {
    on_main(|| {
        let scope = SignalScope::new();

        let observed: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

        scope.run(|| {
            let s = Signal::new(0_i32);

            let spy = Rc::clone(&observed);
            let _eff = guarded_effect({
                let s = s.clone();
                move || {
                    let v = s.get();
                    spy.borrow_mut().push(v);
                }
            });

            // Settle the registration run, then clear so the asserted
            // sequence is flush-driven only.
            SignalRuntime::flush();
            observed.borrow_mut().clear();

            let baseline_len = observed.borrow().len();
            assert_eq!(
                baseline_len, 0,
                "W7 precondition: the spy starts empty after the \
                 registration run is cleared."
            );

            // Write — but DO NOT flush.
            s.set(7);

            // LOAD-BEARING: lazy contract — the subscriber has NOT run.
            assert_eq!(
                observed.borrow().len(),
                baseline_len,
                "W7 lazy (LOAD-BEARING): `set` is lazy — with NO \
                 intervening flush the subscriber effect MUST NOT have \
                 run. A regression making `set` synchronous (firing \
                 subscribers inline) would push an entry here. Observed: \
                 {:?}.",
                observed.borrow()
            );

            // Now flush — the subscriber fires exactly once with `7`.
            SignalRuntime::flush();
            assert_eq!(
                *observed.borrow(),
                vec![7],
                "W7 deferred (LOAD-BEARING): the deferred write fires the \
                 subscriber EXACTLY ONCE on the next flush, observing the \
                 written value 7. Observed: {:?}.",
                observed.borrow()
            );
        });
    });
}
