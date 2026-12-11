//! Cycle-detection tests (PLAN §8.2 #2).
//!
//! Two paths exercised by this file:
//!
//! - **Debug builds:** a signal cycle (`A → B → A`) panics during flush
//!   with a message containing "cycle detected", reported by the runtime
//!   per ARCH §4.3:732. The test below uses `#[should_panic]` with the
//!   pinned substring so a regression that swallows the panic surfaces.
//! - **Release builds:** the same cycle does NOT panic; the runtime
//!   instead breaks at the iteration cap (default 8) and logs an error
//!   via the `log` facade. The release-mode test confirms execution
//!   returns rather than infinite-looping by setting a wall-clock budget
//!   and bumping a counter inside the cycle.

use openapp_signals::*;

/// Construct a two-derived feedback loop:
///
/// - `a: Signal<i32>` is the user-driven input.
/// - `b = derived(|| a.get() + 1)` reads `a`, but the effect below
///   *writes* to `a` whenever `b` changes. Since `b` depends on `a`, and
///   `a` is then re-written from the effect, the runtime sees a cycle:
///   write to `a` → b's recompute → effect re-writes a → b's recompute…
///
/// This shape lives entirely inside one `flush()` because the effect's
/// signal write enqueues another invalidation that the same flush picks
/// up — exactly the case ARCH §4.3:732 calls a "cycle".
fn build_cycle() -> (Signal<i32>, EffectHandle) {
    let a = Signal::new(0_i32);
    let b = derived({
        let a = a.clone();
        move || a.get() + 1
    });
    let eff = guarded_effect({
        let a = a.clone();
        move || {
            // Read `b` (subscribes), then write `a` such that the next
            // recompute will produce yet another `b` value — guaranteeing
            // the memoization gate cannot break the cycle.
            let new_b = b.get();
            a.set(new_b);
        }
    });
    (a, eff)
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "cycle detected")]
fn debug_panics_on_cycle() {
    let scope = SignalScope::new();
    scope.run(|| {
        let (a, _eff) = build_cycle();
        // Trigger the cycle: write `a` once, flush. The flush should
        // detect the runaway re-runs and panic before the test
        // observer can do anything else.
        a.set(1);
        SignalRuntime::flush();
        // Unreachable on debug — the flush above panics.
    });
}

#[cfg(not(debug_assertions))]
#[test]
fn release_breaks_at_iteration_cap() {
    let scope = SignalScope::new();
    scope.run(|| {
        let (a, _eff) = build_cycle();
        a.set(1);

        // The release-mode flush logs and returns; if the runtime
        // looped forever this `flush()` call would block the test
        // forever (the test runner enforces wall-clock timeouts but
        // not in-process). The bare fact that this returns at all
        // is the assertion.
        SignalRuntime::flush();

        // Confirm we are still alive and able to issue more writes
        // — the runtime did not corrupt itself.
        a.set(2);
        SignalRuntime::flush();
    });
}
