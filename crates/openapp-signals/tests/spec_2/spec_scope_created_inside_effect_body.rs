//! SPEC WITNESS W6 (gap G6) — a `SignalScope` created, run, and dropped
//! ENTIRELY INSIDE an effect closure, across multiple effect re-runs, holds
//! the scope-stack discipline: each re-run's inner scope is pushed and
//! popped cleanly, the inner-scope signal is usable, and after every re-run
//! the top-level `current_scope()` is `None`.
//!
//! `SignalScope::run` push/pops via a `Pop` RAII guard (src/scope.rs:61-81)
//! that fires on both normal return and unwind; nothing forbids this
//! nesting inside an effect body, and the inner scope's signal is disposed
//! when the inner scope drops at the end of each effect run. The floor has
//! no coverage of a scope whose ENTIRE lifecycle is inside a re-running
//! effect.
//!
//! BAND-AID-IMMUNITY (AP#15): an ORDERED `Rc<RefCell<Vec<i32>>>` the effect
//! pushes the inner-scope-computed value into; after one re-run the log is
//! `[7, 7]` (registration run + one flush re-run, each computing 7 inside a
//! fresh inner scope). `caught_panic` over the trigger-set + flush is
//! `false`. `current_scope()` is `None` after the effect's runs. Real
//! ordered state, not a bool/return proxy.
//!
//! Single-worker harness mirrors `tests/auto_scope.rs`. Run with
//! `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{current_scope, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

fn caught_panic<F: FnOnce()>(f: F) -> bool {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.is_err()
}

#[test]
fn scope_lifecycle_inside_effect_body_across_reruns() {
    on_main(|| {
        // An outer trigger signal (default scope) makes the effect re-run.
        let trigger = Signal::new(0_i32);

        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in_effect = Rc::clone(&log);

        let _handle = guarded_effect({
            let trigger = trigger.clone();
            move || {
                // Subscribe to the trigger so the effect re-runs on its writes.
                let _ = trigger.get();

                // Create + run + drop an ENTIRE scope inside the effect body.
                let inner = SignalScope::new();
                let value = inner.run(|| {
                    let s = Signal::new(7_i32);
                    // PEEK-IN-SCOPE-OK: reads a signal owned by an inner disposable scope; the outer effect must NOT subscribe to it
                    s.peek()
                });
                // `inner` drops here at end of scope, disposing its signal.
                drop(inner);

                log_in_effect.borrow_mut().push(value);
            }
        });

        // Registration run pushed one 7.
        assert_eq!(
            *log.borrow(),
            vec![7],
            "registration run computes 7 inside a fresh inner scope"
        );
        // Top-level scope stack is clean after the registration run.
        assert!(
            current_scope().is_none(),
            "after the effect's registration run, the scope stack is clean \
             (inner scope's run popped, src/scope.rs:61-81)"
        );

        // Write the trigger and flush => the effect re-runs, building a NEW
        // inner scope. The set+flush must not panic.
        assert!(
            !caught_panic(|| {
                trigger.set(1);
                SignalRuntime::flush();
            }),
            "writing the trigger and flushing must not panic while the \
             effect builds/tears down an inner scope each run"
        );

        // After one re-run the log is [7, 7] — a fresh inner scope each run.
        assert_eq!(
            *log.borrow(),
            vec![7, 7],
            "the effect re-ran once, computing 7 again inside a brand-new \
             inner scope"
        );
        assert!(
            current_scope().is_none(),
            "after the re-run, the top-level scope stack is clean again"
        );

        drop(_handle);
    });
}
