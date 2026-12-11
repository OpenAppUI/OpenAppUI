//! BEHAVIORAL WITNESS — `EffectHandle::persist()` and the handle-less
//! `root_effect_forever()` register an **app-lifetime** effect that keeps
//! firing after the returned value (if any) is dropped, i.e. dropping does
//! NOT dispose. This retires the `root_effect(..) + std::mem::forget(handle)`
//! footgun.
//!
//! Three assertions:
//!
//!   1. **`persist()` neutralizes the handle's Drop.** `root_effect(f)`'s
//!      handle is consumed by `.persist()`; the `()` it yields is dropped at
//!      the end of the statement, yet the effect STILL fires on a subsequent
//!      dep-write + `flush()` and `effect_count()` HOLDS at `baseline + 1`.
//!   2. **`root_effect_forever(f)` returns no guard and keeps firing.** No
//!      `EffectHandle` exists to drop; the effect fires across dep-write +
//!      `flush()` and `effect_count()` holds at `baseline + 1`.
//!   3. **Negative control — dropping a NON-persisted handle disposes.** The
//!      same `root_effect(f)` whose handle is `drop`ped (not persisted)
//!      returns to `baseline` and CEASES to fire. This proves assertions 1/2
//!      are non-vacuous: without `persist` / the handle-less constructor, the
//!      drop tears the effect down — so their survival is genuinely because
//!      the disposing `Drop` was neutralized, not because a root effect can
//!      never be disposed.
//!
//! BAND-AID-IMMUNITY (AP#15): the observable is the REAL per-kind cell count
//! `SignalRuntime::effect_count()` (NOT a return value / bool) PLUS an ordered
//! `Rc<RefCell<Vec<i32>>>` log each effect pushes into — "keeps firing" is
//! proven by BOTH the count holding AND the log growing; "disposed" by BOTH
//! the count dropping AND the log freezing. The flush is pumped after every
//! relevant transition.
//!
//! AP#18 revert-replay (recorded, not run here): making `persist` dispose
//! (e.g. leaving its key set / calling `dispose_computation` instead of
//! clearing the key) re-REDs assertions 1 (and, via `root_effect_forever`'s
//! delegation to `persist`, 2). Deleting `root_effect_forever` breaks
//! assertion 2's compile (absent symbol). Assertion 3 stays GREEN under both
//! reverts (it never persists), which is what makes 1/2 non-vacuous.
//!
//! Single-worker harness mirrors the sibling
//! `harden_scope-lifecycle_effect_scope_owned_default_and_root_escape.rs`.
//! Run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_root_effect, root_effect, Signal, SignalRuntime};

use openapp_test_worker::on_main;

/// Assertion 1 — `EffectHandle::persist()` consumes the handle WITHOUT
/// disposing: the effect keeps firing after the statement's `()` result is
/// dropped.
#[test]
fn persist_keeps_effect_firing_after_returned_unit_dropped() {
    on_main(|| {
        let baseline = SignalRuntime::effect_count();

        let dep = Signal::new(0_i32);
        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

        {
            let log_in_effect = Rc::clone(&log);
            // The handle is consumed by `.persist()`; the `()` it returns is
            // dropped at the end of THIS statement. If `persist` disposed, the
            // effect would be gone before the assertions below.
            root_effect({
                let dep = dep.clone();
                move || {
                    log_in_effect.borrow_mut().push(dep.get());
                }
            });
        }

        // Present + ran once at registration.
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline + 1,
            "persist() must NOT dispose — the effect cell is still present"
        );
        assert_eq!(
            *log.borrow(),
            vec![0],
            "the persisted effect runs once at registration"
        );

        // It STILL fires on a later dep-write + flush.
        dep.set(1);
        SignalRuntime::flush();
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline + 1,
            "the persisted effect's cell holds after a dep-write + flush"
        );
        assert_eq!(
            *log.borrow(),
            vec![0, 1],
            "the persisted effect keeps firing after its handle was consumed by persist()"
        );
    });
}

/// Assertion 2 — `root_effect_forever()` returns no guard; the effect keeps
/// firing (there is nothing to drop).
#[test]
fn root_effect_forever_keeps_firing_with_no_returned_guard() {
    on_main(|| {
        let baseline = SignalRuntime::effect_count();

        let dep = Signal::new(0_i32);
        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

        {
            let log_in_effect = Rc::clone(&log);
            // No binding — `root_effect_forever` returns `()`.
            root_effect({
                let dep = dep.clone();
                move || {
                    log_in_effect.borrow_mut().push(dep.get());
                }
            });
        }

        assert_eq!(
            SignalRuntime::effect_count(),
            baseline + 1,
            "root_effect_forever() registers an effect (no disposing guard returned)"
        );
        assert_eq!(
            *log.borrow(),
            vec![0],
            "root_effect_forever() runs once at registration"
        );

        dep.set(1);
        SignalRuntime::flush();
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline + 1,
            "root_effect_forever()'s cell holds after a dep-write + flush"
        );
        assert_eq!(
            *log.borrow(),
            vec![0, 1],
            "root_effect_forever() keeps firing — no handle ever existed to dispose it"
        );
    });
}

/// Assertion 3 — NEGATIVE CONTROL: the SAME `root_effect(f)` whose handle is
/// DROPPED (not persisted) disposes — count back to baseline, stops firing.
/// This is what makes assertions 1/2 non-vacuous.
#[test]
fn dropping_a_non_persisted_root_effect_handle_disposes() {
    on_main(|| {
        let baseline = SignalRuntime::effect_count();

        let dep = Signal::new(0_i32);
        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

        let handle = {
            let log_in_effect = Rc::clone(&log);
            guarded_root_effect({
                let dep = dep.clone();
                move || {
                    log_in_effect.borrow_mut().push(dep.get());
                }
            })
        };

        assert_eq!(
            SignalRuntime::effect_count(),
            baseline + 1,
            "root_effect present while its handle is held"
        );
        assert_eq!(*log.borrow(), vec![0], "ran once at registration");

        // Drop the handle WITHOUT persisting → the disposing `Drop` fires.
        drop(handle);
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline,
            "dropping a NON-persisted handle disposes the effect (control)"
        );

        // And it ceases to fire.
        dep.set(1);
        SignalRuntime::flush();
        assert_eq!(
            *log.borrow(),
            vec![0],
            "the dropped (non-persisted) effect does not re-run — proving persist()/\
             root_effect_forever() survival in assertions 1/2 is genuinely due to \
             neutralizing the disposing Drop"
        );
    });
}
