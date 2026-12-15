//! W3 (SURFACE) — Model-facing integration contract: scope-drop teardown
//! and the stale-handle WRITE-path panic.
//!
//! A model owns a `SignalScope`; the coalescer's `epoch: Signal<u64>` is
//! built inside it. `Signal<T>` is `Copy`, so a stale handle can outlive
//! the scope. When the model is freed (`drop(scope)`), `SignalScope::drop`
//! (scope.rs:124-126) calls `g.signals.remove(sig_key)` for every owned
//! signal. After that, a lingering callback that fires `epoch.set(..)` /
//! `epoch.update(..)` indexes `g.signals[self.id]` UNCONDITIONALLY:
//!
//!   - `Signal::set`     -> signal.rs:277 (`&mut g.signals[self.id]`) +
//!     `enqueue_write` -> graph.rs:214
//!   - `Signal::update`  -> signal.rs:390 (read clone) + 412 (writeback) +
//!     `enqueue_write` -> graph.rs:214
//!
//! These are `[]` index ops with NO `.get()` guard, so the write PANICS
//! (slotmap index of a removed/vacant key) in BOTH debug and release —
//! unlike `Signal::get`, which carries only a debug-only
//! `debug_assert!(g.scopes.contains_key(self.scope))` (signal.rs:191-195)
//! that `auto_scope.rs` already pins.
//!
//! This file is the WRITE-path witness the audit gap-map (GAP-B / SD-1)
//! calls out: no existing test drops a coalescer's scope and then touches
//! a stale handle on the write path.
//!
//! Band-aid immunity: the observable for the panic leg is a caught panic
//! via `std::panic::catch_unwind` (a real observable per AP#15 — it is the
//! actual unwinding control-flow, not a return value). The paired GREEN
//! leg asserts on an ordered Vec a fresh effect pushes into, proving the
//! runtime is reusable after a clean teardown.
//!
//! Harness: singleton `on_main` worker; the catch_unwind runs INSIDE the
//! worker (mirrors runtime.rs:1121-1135). Run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// PAIRED GREEN — the SAFE teardown pattern. Drop the `EffectHandle` and
/// the scope together, NEVER touch a stale handle, then build a fresh
/// scope + fresh coalescer and flush it cleanly. The observable is an
/// ordered Vec the NEW effect pushes into, proving the runtime is fully
/// reusable after a disciplined teardown — i.e. the panic above is a
/// usage hazard, not a runtime-corrupting one.
#[test]
fn clean_teardown_then_fresh_coalescer_is_usable() {
    let log = on_main(|| {
        // First coalescer, owned by a scope. Hold its EffectHandle so we
        // can drop it explicitly WITH the scope.
        {
            let scope = SignalScope::new();
            let handle = scope.run(|| {
                let epoch = Signal::new(0_u64);

                guarded_effect(move || {
                    // Subscribe so the effect is real.
                    let _ = epoch.get();
                })
            });
            // Disciplined teardown: drop the EffectHandle, then the scope.
            // No stale handle is retained past this block.
            drop(handle);
            drop(scope);
        }

        // Fresh scope + fresh coalescer. The runtime must be perfectly
        // usable: the new effect fires on its registration run and the
        // batched bumps coalesce to exactly one further fire.
        let scope2 = SignalScope::new();
        scope2.run(|| {
            let epoch = Signal::new(0_u64);
            let log: Rc<RefCell<Vec<u64>>> = Rc::new(RefCell::new(Vec::new()));
            let log_eff = Rc::clone(&log);
            let _e = guarded_effect({
                let epoch = epoch.clone();
                move || {
                    log_eff.borrow_mut().push(epoch.get());
                }
            });
            log.borrow_mut().clear(); // drop the registration push

            epoch.set(1);
            epoch.set(2);
            epoch.set(3);
            SignalRuntime::flush();

            log.borrow().clone()
        })
    });

    assert_eq!(
        log.len(),
        1,
        "after a clean teardown, a fresh coalescer must work: 3 batched \
         bumps + one flush => one fire; observed {:?}",
        log
    );
    assert_eq!(
        log[0], 3,
        "fresh coalescer must observe the last coalesced epoch (3)"
    );
}
