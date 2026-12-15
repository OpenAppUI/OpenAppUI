//! SPEC WITNESS W5 (gap G5) — drop the scope that OWNS a dependency signal
//! while a LIVE consumer derived (owned by a DIFFERENT, still-alive scope)
//! is subscribed to it. The drop itself must not panic, the SUBSEQUENT
//! flush must not panic, and the consumer must NOT re-run on the disposed
//! dependency.
//!
//! `SignalScope::drop` removes each owned signal cell and retains it OUT of
//! every subscribing computation's `deps`
//! (`comp.deps.retain(|s| *s != sig_key)`, src/scope.rs:143-150), even when
//! the subscriber lives in another scope. The floor file
//! (`harden_scope-lifecycle_effect_outlives_dep_scope_flush_safe.rs`) pins
//! the EFFECT-direct-dep case; this pins the longer chain
//! source -> consumer `derived` -> witness `effect`, with the source's
//! scope dropped out from under a live derived — exercising the
//! retains-out path through a Derived computation, then the flush.
//!
//! BAND-AID-IMMUNITY (AP#15):
//!   * `caught_panic(|| drop(owner))` is `false` — the drop does not panic.
//!   * `caught_panic(SignalRuntime::flush)` is `false` — the post-drop flush
//!     does not panic.
//!   * an ORDERED `Vec<i32>` the witness effect pushes the consumer derived's
//!     value into is UNCHANGED across the post-drop flush — proving the
//!     consumer did not re-run on the disposed dependency.
//! No bool/return proxies.
//!
//! Single-worker harness mirrors `tests/auto_scope.rs`. Run with
//! `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

fn caught_panic<F: FnOnce()>(f: F) -> bool {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.is_err()
}

#[test]
fn drop_dep_scope_under_live_consumer_no_panic_no_rerun() {
    on_main(|| {
        // The SOURCE signal is owned by `owner`. The CONSUMER derived is
        // owned by a separate, longer-lived `consumer_scope`.
        let owner = SignalScope::new();
        let consumer_scope = SignalScope::new();

        let source = owner.run(|| Signal::new(2_i32));

        // The witness effect (owned by its EffectHandle) reads the consumer
        // derived and records the value into an ordered log.
        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in_effect = Rc::clone(&log);

        let _handle = consumer_scope.run(|| {
            let consumer = derived(move || source.get() * 10);
            guarded_effect(move || {
                log_in_effect.borrow_mut().push(consumer.get());
            })
        });

        // Registration ran the chain once: source=2 -> consumer=20.
        assert_eq!(
            *log.borrow(),
            vec![20],
            "registration run records the initial consumer value (2*10=20)"
        );

        // Drop the scope that OWNS the source signal, out from under the
        // live consumer derived. The drop must not panic.
        assert!(
            !caught_panic(|| drop(owner)),
            "dropping the dependency's owning scope must NOT panic even \
             while a live consumer derived is subscribed (retains-out, \
             src/scope.rs:143-150)"
        );

        // The post-drop flush must not panic.
        assert!(
            !caught_panic(SignalRuntime::flush),
            "flush() after the source's scope was dropped must NOT panic — \
             the dep was retained out of the consumer's computation"
        );

        // And the consumer did NOT re-run on the disposed dependency:
        // the ordered log is unchanged from the registration run.
        assert_eq!(
            *log.borrow(),
            vec![20],
            "the consumer must NOT re-run after its source's scope was \
             dropped — the disposed dep is no longer a live subscription"
        );

        // Keep the handle + consumer scope alive until the assertions
        // complete so their Drops don't unsubscribe early.
        drop(_handle);
        drop(consumer_scope);
    });
}
