//! PROVE-IT — Bug #10 [P3]: Zero-duration non-Spring `animate_to` never
//! writes the target (dead `is_zero` guard).
//!
//! WHAT THIS ASSERTS (Style A RED WITNESS — assert the CORRECT post-fix
//! behavior): with `reduce_motion` OFF, an `Animated<f32>` constructed with
//! `Duration::ZERO` + `Easing::Linear`, then `animate_to(target)`, then ONE
//! `advance_animations` tick, must land its wrapped signal on `target` and
//! report `is_animating() == false`. A zero-duration animation is, by
//! definition, instantaneously complete: the next read must see the target.
//!
//! DEFECT (`crates/openapp-widget/src/animation.rs`): in the duration-easing
//! branch of `AnimatedTickable::tick`, the first statement is
//! `if inner_ref.elapsed >= inner_ref.duration { return false; }` (line ~928).
//! With `Duration::ZERO`, `animate_to` resets `elapsed = Duration::ZERO`, so on
//! the first tick `0 >= 0` is TRUE and the method returns early — BEFORE the
//! `let t = if inner_ref.duration.is_zero() { 1.0 } ...` guard (line ~935) that
//! would have eased to `t = 1.0` and written `target`. The `is_zero` guard is
//! therefore dead/unreachable, the wrapped `signal.set(...)` at the tail of
//! `tick` (line ~951) never runs, and the signal stays pinned at the START
//! value while `is_animating()` (which is `elapsed < duration` → `0 < 0` →
//! false) cheerfully reports "done".
//!
//! PREDICTED ORIGIN/MAIN OUTCOME (RED): `assert_target_written` FAILS at the
//! "signal must equal target" assertion — the peeked value is the START (0.0),
//! not the target (42.0). The companion `assert_color_target_written` likewise
//! fails: the color stays at the start (transparent black) instead of opaque
//! white. is_animating() is already false on buggy main, so the failure is
//! specifically the *unwritten target*, which is the heart of the bug.
//!
//! WHY THIS IS NOT A TAUTOLOGY: it drives the genuine public app path — an
//! `Animated` minted inside an installed `Runtime::scope_run` animation scope
//! (so it is registered + actually ticked), `reduce_motion` explicitly OFF (so
//! `animate_to` does NOT take the `snap_to` shortcut that would trivially write
//! the value), and the write is observed only AFTER a real
//! `Runtime::advance_animations` tick — never by poking a private field or the
//! panicking line directly. A non-zero-duration sibling assertion confirms the
//! harness itself does drive writes, so a green here means the zero-duration
//! path genuinely completed, not that the test under-constrains.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Easing};
use openapp_widget::Runtime;

// ---------------------------------------------------------------------------
// Singleton-worker thread pin (mirrors seam_animated_value_lifecycle.rs) so the
// openapp_signals::SignalRuntime main-thread assertion passes under cargo's
// per-test threads.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

fn make_runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

// ---------------------------------------------------------------------------
// Bug #10 — zero-duration non-Spring animate_to must write the target.
// ---------------------------------------------------------------------------

#[test]
fn assert_target_written() {
    on_main(|| {
        // reduce_motion OFF — this is the load-bearing precondition: it forces
        // animate_to down the real tick-driven path instead of the snap_to
        // shortcut (which would trivially write the value and hide the bug).
        set_reduce_motion_for_test(false);

        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            // Duration::ZERO + a non-Spring easing — the exact trigger.
            let a = animated::<f32>(0.0, Duration::ZERO, Easing::Linear);
            a.animate_to(42.0);
            a
        });

        // One real frame tick through the public runtime API. A genuine app
        // hits this every frame via Runtime's about_to_wait animation driver.
        let _still_active = runtime.advance_animations(Duration::from_millis(16));

        // CORRECT post-fix behavior: a zero-duration animation is instantly
        // complete, so the signal must hold the target after the tick.
        let v = a.value_signal().peek();
        assert!(
            (v - 42.0).abs() < 1e-6,
            "zero-duration animate_to(42.0) + a tick must write the TARGET to \
             the signal; got {v} (buggy origin/main leaves it pinned at the \
             start 0.0 because the duration-easing branch returns early on \
             `elapsed(0) >= duration(0)`, skipping the `is_zero -> t=1.0` \
             guard and the tail signal.set)",
        );

        // And it must report done (true on buggy main too, but pinned here so
        // a future fix that writes the target yet leaves the clock un-settled
        // is also caught).
        assert!(
            !a.is_animating(),
            "zero-duration animation must be complete after a tick"
        );
    });
}

/// Companion over `Animated<Color>` — the same dead-guard skip drops ALL four
/// channels, so the color stays at the start (transparent black) instead of
/// opaque white. Exercises the identical public path on a non-f32 `Lerp`.
#[test]
fn assert_color_target_written() {
    on_main(|| {
        set_reduce_motion_for_test(false);

        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = animated::<Color>(Color::rgba(0, 0, 0, 0), Duration::ZERO, Easing::Linear);
            a.animate_to(Color::rgba(255, 255, 255, 255));
            a
        });

        let _still_active = runtime.advance_animations(Duration::from_millis(16));

        let c = a.value_signal().peek();
        assert!(
            c.r() == 255 && c.g() == 255 && c.b() == 255 && c.a() == 255,
            "zero-duration Animated<Color> animate_to(opaque white) + a tick \
             must write the target; got rgba({},{},{},{}) — buggy origin/main \
             leaves it at the transparent-black start",
            c.r(),
            c.g(),
            c.b(),
            c.a(),
        );
    });
}

/// Control: the SAME harness over a NON-zero duration animation, driven past
/// its end in one tick, DOES land the target. This proves the harness genuinely
/// drives signal writes — so a green `assert_target_written` means the
/// zero-duration path actually completed, not that the test under-constrains.
#[test]
fn control_nonzero_duration_completes_normally() {
    on_main(|| {
        set_reduce_motion_for_test(false);

        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(50), Easing::Linear);
            a.animate_to(42.0);
            a
        });

        // Drive past the 50ms duration in one shot.
        let still_active = runtime.advance_animations(Duration::from_millis(100));
        assert!(!still_active, "past-duration tick must report inactive");

        let v = a.value_signal().peek();
        assert!(
            (v - 42.0).abs() < 1e-6,
            "non-zero duration past its end must land the target 42.0, got {v}"
        );
    });
}
