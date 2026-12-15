//! P3.5 — `Animated<T>` lifecycle, `Easing` curves, and
//! `Runtime::advance_animations` semantics. Per card
//! `docs/build/phase3/p3-5-animation-primitives-runtime-tick.md` test
//! section + INDEX:594-660.
//!
//! All tests run pinned to a singleton main-thread worker so the
//! `openapp_signals::SignalRuntime` thread assertion passes.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Easing};
use openapp_widget::Runtime;

// ---------------------------------------------------------------------------
// Singleton-worker thread pin (mirrors other Phase-1 tests).
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

fn make_runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

// ---------------------------------------------------------------------------
// Animated<T> lifecycle
// ---------------------------------------------------------------------------

#[test]
fn seam_animated_initial_state_is_not_animating() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            assert!(
                !a.is_animating(),
                "fresh animated() must NOT report animating"
            );
        });
    });
}

#[test]
fn seam_animated_animate_to_marks_active() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            assert!(
                a.is_animating(),
                "after animate_to, is_animating() must return true"
            );
        });
    });
}

#[test]
fn seam_animated_advance_by_half_duration_yields_midpoint() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let a_holder = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            a
        });
        // Tick half the duration. Linear easing → midpoint.
        let still_active = runtime.advance_animations(Duration::from_millis(100));
        assert!(still_active, "100ms into a 200ms animation is still active");
        let v = a_holder.value_signal().peek();
        assert!(
            (v - 5.0).abs() < 1e-3,
            "midpoint of 0→10 linear at t=0.5 = 5.0, got {}",
            v
        );
    });
}

/// `Animated<Color>` interpolates ALL FOUR channels via `Lerp for
/// Color` (ARCHITECTURE.md §12.4 L4838-4848). The f32 test above only
/// drives the `Animated<f32>` path, so it stays green if Color's alpha
/// lerp is dropped or pinned. This companion drives `Animated<Color>`
/// through the same public surface and pins channel-wise alpha.
#[test]
fn seam_animated_color_advance_lerps_all_channels() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = animated::<Color>(
                Color::rgba(0, 0, 0, 0),
                Duration::from_millis(200),
                Easing::Linear,
            );
            a.animate_to(Color::rgba(255, 255, 255, 255));
            a
        });
        // Advance to t=0.5; each channel lerps 0→255 → 127.5 → 128.
        runtime.advance_animations(Duration::from_millis(100));
        let c = a.value_signal().peek();
        assert!(
            c.a() == 127 || c.a() == 128,
            "Animated<Color> must lerp the ALPHA channel, not pin it to 255; got a={}",
            c.a()
        );
        assert!(
            c.r() == 127 || c.r() == 128,
            "Animated<Color> must lerp the RED channel; got r={}",
            c.r()
        );
    });
}

#[test]
fn seam_animated_advance_past_duration_completes() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let a_holder = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            a
        });
        let still_active = runtime.advance_animations(Duration::from_millis(300));
        assert!(
            !still_active,
            "300ms past a 200ms animation must report inactive"
        );
        assert!(
            !a_holder.is_animating(),
            "is_animating() false post-complete"
        );
        let v = a_holder.value_signal().peek();
        assert!(
            (v - 10.0).abs() < 1e-3,
            "completed animation lands at target 10.0, got {}",
            v
        );
    });
}

#[test]
fn seam_animated_snap_to_completes_immediately() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.snap_to(7.0);
            assert!(!a.is_animating(), "snap_to must complete immediately");
            assert!(
                (a.value_signal().peek() - 7.0).abs() < 1e-6,
                "snap_to sets the signal to its target value immediately"
            );
        });
    });
}

#[test]
fn seam_animated_drop_removes_from_runtime_registry() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let len_before = runtime.animation_registry_len_for_test();
        runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(5.0);
            // Drop here — `a` falls out of scope at end of closure.
        });
        let len_after = runtime.animation_registry_len_for_test();
        assert_eq!(
            len_after, len_before,
            "Animated::drop must unregister; len before = {}, after = {}",
            len_before, len_after
        );
        // Subsequent tick must not panic.
        let _ = runtime.advance_animations(Duration::from_millis(10));
    });
}

// ---------------------------------------------------------------------------
// Easing curve shapes
// ---------------------------------------------------------------------------

#[test]
fn seam_easing_linear_t_equals_input() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        // Use the public surface (Animated::animate_to + advance) to
        // observe linear easing's output: with `Linear`, midpoint is
        // exact average regardless of curve.
        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(100), Easing::Linear);
            a.animate_to(100.0);
            a
        });
        runtime.advance_animations(Duration::from_millis(50));
        let v = a.value_signal().peek();
        assert!(
            (v - 50.0).abs() < 1e-3,
            "Linear at t=0.5 must be 50.0, got {}",
            v
        );
    });
}

/// `EaseIn` (t²) and `EaseOut` (1-(1-t)²) are DISTINCT curves
/// (ARCHITECTURE.md §12.4 L4876-4884). The Linear test above leaves
/// both untouched, so an EaseIn↔EaseOut swap is invisible to it. Probe
/// both through the public surface at an OFF-midpoint t=0.25 where the
/// two curves diverge (6.25 vs 43.75); the swap fails both.
#[test]
fn seam_easing_ease_in_vs_ease_out_distinct_off_midpoint() {
    on_main(|| {
        set_reduce_motion_for_test(false);

        let mut runtime = make_runtime();
        let ein = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(100), Easing::EaseIn);
            a.animate_to(100.0);
            a
        });
        // t=0.25 → EaseIn = 100 * 0.25² = 6.25.
        runtime.advance_animations(Duration::from_millis(25));
        let v_in = ein.value_signal().peek();
        assert!(
            (v_in - 6.25).abs() < 0.5,
            "EaseIn at t=0.25 → 100*0.0625 = 6.25, got {v_in}"
        );

        let mut runtime2 = make_runtime();
        let eout = runtime2.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(100), Easing::EaseOut);
            a.animate_to(100.0);
            a
        });
        // t=0.25 → EaseOut = 100 * (1 - 0.75²) = 43.75.
        runtime2.advance_animations(Duration::from_millis(25));
        let v_out = eout.value_signal().peek();
        assert!(
            (v_out - 43.75).abs() < 0.5,
            "EaseOut at t=0.25 → 100*0.4375 = 43.75, got {v_out}"
        );
    });
}

#[test]
fn seam_easing_ease_in_out_symmetry_around_midpoint() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        // EaseInOut is piecewise (2t² for t<0.5, 1-(2(1-t))²/2 for
        // t>=0.5), continuous at t=0.5 (ARCHITECTURE.md §12.4
        // L4876-4884). The midpoint-only check (t=0.5 → 50) evaluates
        // ONLY the right branch and is blind to a discontinuity in the
        // LEFT branch. Probe both branches incrementally through the
        // public surface to pin the shape + the join.
        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(100), Easing::EaseInOut);
            a.animate_to(100.0);
            a
        });

        // Left branch at t=0.25 → 100 * (2 * 0.25²) = 12.5. Replacing
        // the t<0.5 piece with t² (→ 6.25) fails this.
        runtime.advance_animations(Duration::from_millis(25));
        let v25 = a.value_signal().peek();
        assert!(
            (v25 - 12.5).abs() < 0.6,
            "EaseInOut at t=0.25 → 100*(2*0.0625) = 12.5, got {v25}"
        );

        // Join at t=0.5 → 50 (continuity).
        runtime.advance_animations(Duration::from_millis(25));
        let v50 = a.value_signal().peek();
        assert!(
            (v50 - 50.0).abs() < 0.6,
            "EaseInOut at t=0.5 must be ~50.0 (piecewise join), got {v50}"
        );

        // Right branch at t=0.75 → 100 * (1 - (2*0.25)²/2) = 87.5.
        runtime.advance_animations(Duration::from_millis(25));
        let v75 = a.value_signal().peek();
        assert!(
            (v75 - 87.5).abs() < 0.6,
            "EaseInOut at t=0.75 → 100*(1-(0.5)²/2) = 87.5, got {v75}"
        );
    });
}

// ---------------------------------------------------------------------------
// Runtime::advance_animations return semantics
// ---------------------------------------------------------------------------

#[test]
fn seam_runtime_advance_animations_returns_false_when_idle() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let active = runtime.advance_animations(Duration::from_millis(16));
        assert!(
            !active,
            "no registered animations -> advance_animations returns false"
        );
    });
}

#[test]
fn seam_runtime_advance_animations_returns_true_during_active() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let _a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            a
        });
        let active = runtime.advance_animations(Duration::from_millis(10));
        assert!(
            active,
            "one active animation must produce advance_animations -> true"
        );
    });
}

#[test]
fn seam_runtime_advance_animations_returns_false_after_all_complete() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let _a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(50), Easing::Linear);
            a.animate_to(10.0);
            a
        });
        // Drive past the duration in one shot.
        let active = runtime.advance_animations(Duration::from_millis(100));
        assert!(!active, "post-completion advance returns false");
    });
}

// Decision 5 — `Runtime::tick` test-helper untouched verification.
// `Runtime::tick(&mut self, events: &[UiEvent], viewport: Size,
// painter: &mut dyn Painter)` MUST still exist at the canonical
// `runtime.rs:1458` signature.
#[test]
fn seam_runtime_tick_test_helper_untouched() {
    on_main(|| {
        // Static-fn-pointer assertion against the canonical signature.
        // If the existing test-only `Runtime::tick` is renamed or
        // resignatured (Decision 5 violation), this fails to compile.
        type TickFn = fn(
            &mut Runtime,
            &[openapp_platform::UiEvent],
            openapp_geo::Size,
            &mut dyn openapp_paint::Painter,
        );
        let _f: TickFn = Runtime::tick;
    });
}

// ---------------------------------------------------------------------------
// Pause-on-Occluded
// ---------------------------------------------------------------------------

#[test]
fn seam_animation_does_not_advance_while_occluded() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            a
        });
        runtime.set_occluded(true);
        // Drive what would otherwise complete the animation.
        let active = runtime.advance_animations(Duration::from_millis(500));
        assert!(
            !active,
            "occluded runtime returns false from advance_animations"
        );
        // Signal value still at the pre-occlusion baseline (initial value 0.0).
        let v = a.value_signal().peek();
        assert!(
            (v - 0.0).abs() < 1e-3,
            "occluded: signal unchanged from initial 0.0, got {}",
            v
        );
    });
}

#[test]
fn seam_animation_resumes_at_same_t_after_unocclusion() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            a
        });
        // Advance 50ms — t = 0.25.
        runtime.advance_animations(Duration::from_millis(50));
        let pre = a.value_signal().peek();
        assert!(
            (pre - 2.5).abs() < 1e-3,
            "pre-occlusion midpoint at t=0.25 is 2.5, got {}",
            pre
        );

        runtime.set_occluded(true);
        // Simulate 1000ms wall-clock during occlusion — drive should
        // NOT advance the animation.
        let _ = runtime.advance_animations(Duration::from_millis(1000));
        let mid = a.value_signal().peek();
        assert!(
            (mid - 2.5).abs() < 1e-3,
            "during occlusion the value freezes at 2.5, got {}",
            mid
        );

        runtime.set_occluded(false);
        // Now advance 50ms more — t = 0.5.
        runtime.advance_animations(Duration::from_millis(50));
        let post = a.value_signal().peek();
        assert!(
            (post - 5.0).abs() < 1e-3,
            "post-unocclusion at t=0.5 the value is 5.0, got {}",
            post
        );
    });
}
