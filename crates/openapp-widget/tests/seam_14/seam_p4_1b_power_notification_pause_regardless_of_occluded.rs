//! P4.1b AP#15 RED-on-disk diagnostic — power-notification pause is
//! INDEPENDENT of `WindowEvent::Occluded` state.
//!
//! # What this pins
//!
//! Per `docs/ARCHITECTURE.md` §12.4 lines 4715-4721 + `docs/build/phase4/INDEX.md`
//! § D2 (Animation system follows ARCH §12.4 verbatim) + `docs/build/phase4/p4-1b-power-notification-pause.md`
//! § Sub-deliverable D: the runtime MUST pause every active `Animated<T>` when
//! a `PowerState::WillSleep` notification arrives, REGARDLESS of whether the
//! owning window is currently occluded. The two pause sources
//! (`WindowEvent::Occluded` and platform power-notification) are independent
//! axes per INDEX D2; pause fires on EITHER, resume requires BOTH cleared.
//!
//! # AP#15 RED witness shape (P4.1b-diag)
//!
//! At the P4.1b-diag commit (this commit) the supporting infrastructure is
//! intentionally a skeleton:
//!
//! - `openapp_platform_services::MockPowerService::new()` body is `todo!()`.
//! - `openapp_platform_services::MockPowerService::trigger()` body is `todo!()`.
//! - `crates/openapp-widget/src/runtime.rs` has NO
//!   `power_service_subscription` field — `Runtime` does not subscribe to
//!   any `PowerService` yet.
//!
//! Consequence: this test panics at `MockPowerService::new()`'s `todo!()`
//! site (or, equivalently, the `trigger()` site if `new()` is reached) —
//! the RED witness IS the panic at the named-mechanism site. The maker
//! dispatching the P4.1b main card (Sub-deliverables A through C) flips this
//! test GREEN by:
//!
//! 1. Implementing `MockPowerService::new` + `trigger` with a real inner
//!    `Signal<PowerState>` (Sub-deliverable A).
//! 2. Wiring `Runtime::power_service_subscription` so a `WillSleep` write
//!    pauses the animation registry independently of `Runtime::set_occluded`
//!    (Sub-deliverable C). Pause-on-occluded is already shipped at
//!    `crates/openapp-widget/src/runtime.rs:755` (Phase 3); the main maker
//!    adds a SIBLING axis, not a refactor of the existing axis.
//!
//! Per anti-pattern #15 (BINDING from Phase 3.1 onward), this RED witness
//! lands BEFORE the main maker dispatches; the maker's acceptance gate is
//! this diagnostic turning GREEN, not just `cargo test --workspace`
//! passing (the symptom-only-green failure mode AP#15 closes).
//!
//! # Mechanism description (per AP#17 + the `// SEAM-TEST-TAXONOMY:` comment
//! below)
//!
//! The mechanism named in the taxonomy comment is
//! `power-notification-pause-independent-of-occluded`. Reverting any of
//! the three Sub-deliverables (A/B/C) MUST turn this test red:
//!
//! - Revert A → `MockPowerService::new()` panics at `todo!()` → RED.
//! - Revert B → not exercised by this test (B is the macOS real impl; the
//!   diagnostic uses the mock).
//! - Revert C → `Runtime` does not subscribe → `trigger(WillSleep)` is a
//!   no-op against the animation tick → `advance_animations(10s)` ticks
//!   the animation past `t=1.0` → the final assertion (`t ≈ 0.2`) fails.
//!
//! Either revert produces a clear failure at a named site. The AP#17
//! audit catches a vacuous `mechanism=` string at machine-check time.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_platform_services::{MockPowerService, PowerState};
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Easing};
use openapp_widget::Runtime;

// ---------------------------------------------------------------------------
// Singleton-worker thread pin.
//
// Mirrors the pattern in
// `crates/openapp-widget/tests/seam_13/seam_animated_value_lifecycle.rs` so the
// `openapp_signals::SignalRuntime` main-thread assertion passes across the
// `Animated::value_signal()` path. The `openapp-platform-services::Signal` chain
// inherits the same main-thread pin (Signals are `!Send`).
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

fn make_runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

// ---------------------------------------------------------------------------
// The diagnostic.
// ---------------------------------------------------------------------------

// SEAM-TEST-TAXONOMY: cell=D2 × L6; kind=diagnostic; mechanism=power-notification-pause-independent-of-occluded
#[test]
fn power_notification_pauses_animation_regardless_of_occluded_state() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();

        // Construct a 1000ms linear animation from 0.0 → 10.0.
        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(1000), Easing::Linear);
            a.animate_to(10.0);
            a
        });

        // Advance the mock clock 200ms → t = 0.2 → value = 2.0 (linear).
        let still_active = runtime.advance_animations(Duration::from_millis(200));
        assert!(
            still_active,
            "after 200ms of a 1000ms animation, advance_animations must \
             return true (animation is still active)"
        );
        let pre_sleep = a.value_signal().peek();
        assert!(
            (pre_sleep - 2.0).abs() < 1e-3,
            "pre-condition: at t=0.2 the linear interpolation of 0.0 → 10.0 \
             must equal 2.0; got {} (this assertion failing indicates a \
             pre-existing regression in the Phase-3 animation tick, NOT \
             the P4.1b diagnostic mechanism)",
            pre_sleep
        );

        // Confirm the window is NOT occluded — the diagnostic's binding
        // contract is that power-notification pause fires REGARDLESS of
        // occluded state.
        assert!(
            !runtime.is_occluded(),
            "pre-condition: the runtime must not be occluded at the WillSleep \
             site, so the diagnostic isolates the power-notification axis \
             from the occluded axis per INDEX D2 (pause-source independence)"
        );

        // Construct the mock power service and emit WillSleep with the
        // window NOT occluded.
        //
        // At the P4.1b-diag commit, `MockPowerService::new()` panics at
        // `todo!("P4.1b main maker implements")` — that panic IS the RED
        // witness. The taxonomy comment above pins the named mechanism
        // (`power-notification-pause-independent-of-occluded`); the
        // panic-site stack trace points at
        // `crates/openapp-platform-services/src/power.rs` where the
        // missing implementation lives.
        //
        // Post-P4.1b main maker: `MockPowerService::new()` returns a
        // real service, `install_power_service` wires the runtime's
        // reactive effect to its `state_signal()`, and the subsequent
        // `trigger(WillSleep)` flips the runtime's `power_paused`
        // flag — the next `advance_animations` short-circuits and
        // the final assertion turns GREEN.
        //
        // **Test-API drift (P4.1b main maker, documented per spec
        // "IMPORTANT — minor test-API drift handling").** The diag-
        // foundation author authored against the skeleton; the main
        // maker's `install_power_service` wiring call is added here
        // because the diag-foundation author had no API to bind to.
        // Assertion logic unchanged.
        let power = MockPowerService::new();
        runtime.install_power_service(&power);
        power.trigger(PowerState::WillSleep);
        // Drain the signal-flush queue so the `install_power_service`
        // effect actually fires for the WillSleep write. Per
        // `crates/openapp-signals/src/signal.rs:243` (Signal::set
        // doc), writes are observable AFTER the next
        // `SignalRuntime::flush()` — not synchronously.
        openapp_signals::SignalRuntime::flush();

        // Advance the mock clock by 10 seconds. With Sub-deliverable C
        // wired, this is a no-op against the animation tick (paused);
        // without it, the animation runs to completion (t > 1.0,
        // clamped, value = 10.0).
        let _active_during_sleep = runtime.advance_animations(Duration::from_secs(10));

        // Resume the system.
        power.trigger(PowerState::DidWake);

        // The contract: the animation value freezes at t = 0.2 (value =
        // 2.0) during the WillSleep → DidWake span. With the P4.1b main
        // maker's wiring landed, this assertion is GREEN; at the
        // P4.1b-diag commit it is unreachable because the test panics
        // earlier at `MockPowerService::new()`.
        let post = a.value_signal().peek();
        assert!(
            (post - 2.0).abs() < 1e-3,
            "power-notification-pause-independent-of-occluded contract \
             violated: expected value = 2.0 (t = 0.2 preserved across \
             WillSleep → DidWake while window NOT occluded), got {}. \
             Mechanism: the runtime did not subscribe to \
             `PowerService::state_signal()` and pause the animation \
             registry on WillSleep (Sub-deliverable C of \
             `docs/build/phase4/p4-1b-power-notification-pause.md`); \
             see ARCH §12.4 lines 4715-4721 + INDEX D2.",
            post
        );
    });
}
