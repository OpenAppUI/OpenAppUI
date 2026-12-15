//! P3.5 — initiation-race fix + `reduce_motion` snap-to-target gate.
//! Per ARCH §12.4:4427-4436 and PLAN §8.4 #9.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Easing};
use openapp_widget::Runtime;

use openapp_test_worker::on_main;

/// Phase 4.2 P4.2.4 re-anchor.
///
/// Pre-P4.2.4 `Animated::animate_to` synchronously fired the
/// per-runtime `repaint_request` closure as an initiation-race kick;
/// this test counted that closure fire. P4.2.4 deleted the closure
/// (and the kick) — animation ticks now drive paint via `Signal::set`
/// on the wrapped signal, which registers on the framework's one-state
/// pending-work channel (`SignalRuntime::has_pending()`, ARCH §12.2).
///
/// Band-aid-immune: asserts `has_pending()` (the dirty-work channel),
/// with a post-`flush()` `!has_pending()` precondition.
#[test]
fn seam_animate_to_drives_paint_via_signal_has_pending() {
    on_main(|| {
        use openapp_signals::SignalRuntime;

        set_reduce_motion_for_test(false);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        // Keep `a` alive across the tick — dropping it unregisters the
        // animation from the registry before `advance_animations` runs.
        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            a
        });

        // Clean baseline (mirrors the be40071 witnesses).
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "precondition: no pending signals after a flush"
        );

        // A tick advances the animation and writes the wrapped
        // `Signal<f32>` — the write that drives the next paint via the
        // one-state pending-work channel.
        runtime.advance_animations(Duration::from_millis(50));
        // Keep `a` alive until after the tick observes has_pending.
        assert!(
            a.is_animating(),
            "animation still in flight after a 50ms tick"
        );

        assert!(
            SignalRuntime::has_pending(),
            "animate_to + a tick must register on \
             SignalRuntime::has_pending() (the animation's Signal::set \
             drives paint via the one-state wake path — the deleted \
             repaint-closure kick was redundant)."
        );
    });
}

#[test]
fn seam_animated_reduce_motion_true_snaps_to_target_on_same_frame() {
    on_main(|| {
        set_reduce_motion_for_test(true);
        let runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(42.0);
            assert!(
                !a.is_animating(),
                "reduce_motion=true: animate_to must snap (is_animating false)"
            );
            assert!(
                (a.value_signal().peek() - 42.0).abs() < 1e-6,
                "reduce_motion=true: value must equal target immediately"
            );
        });
        // Restore for downstream tests.
        set_reduce_motion_for_test(false);
    });
}

#[test]
fn seam_animated_reduce_motion_false_animates_normally() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            a
        });
        // Right after animate_to (no tick yet), value should still be
        // at the initial 0.0 (current lags target by one frame). The
        // critical assertion is `is_animating == true`.
        assert!(a.is_animating(), "reduce_motion=false: animation is active");
        let before_tick = a.value_signal().peek();
        assert!(
            (before_tick - 0.0).abs() < 1e-3,
            "pre-tick value still at initial 0.0, got {}",
            before_tick
        );
        // After half-duration tick, value at midpoint.
        runtime.advance_animations(Duration::from_millis(100));
        let mid = a.value_signal().peek();
        assert!(
            (mid - 5.0).abs() < 1e-3,
            "post-half-tick value at midpoint 5.0, got {}",
            mid
        );
    });
}
