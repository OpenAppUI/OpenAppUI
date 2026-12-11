//! `Animated::animate_to_with` times ONE launch.
//!
//! A motion role's `(duration, easing)` applies to the transition it starts and
//! nothing after it: a later plain `animate_to` runs on the animation's own
//! configured timing again, and a spring stays a spring. Both arms drive the
//! real `Runtime::advance_animations` tick and read `is_animating()` / the
//! value signal.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_style::MotionEasing;
use openapp_test_worker::on_main;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{animated, spring, Easing, Runtime, SpringConfig};

fn runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

const FRAME: Duration = Duration::from_millis(16);

#[test]
fn a_plain_animate_to_after_a_role_launch_uses_the_configured_duration() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut rt = runtime(0xD2_0101);
        let a = rt.scope_run(|| animated(0.0f32, Duration::from_millis(1000), Easing::Linear));

        // A short role launch runs to completion.
        a.animate_to_with(1.0, (Duration::from_millis(32), MotionEasing::Linear));
        for _ in 0..10 {
            rt.advance_animations(FRAME);
        }
        assert!(!a.is_animating(), "the 32 ms role launch has finished");

        // The plain launch is timed by the animation's own 1 s duration.
        a.animate_to(2.0);
        for _ in 0..10 {
            rt.advance_animations(FRAME);
        }
        assert!(
            a.is_animating(),
            "160 ms into a 1 s animation it is still running — animate_to_with must not \
             have replaced the configured duration"
        );
    });
}

#[test]
fn a_spring_stays_a_spring_after_a_role_launch() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut rt = runtime(0xD2_0102);
        // Underdamped: a spring launch overshoots its target, a duration curve cannot.
        let a = rt.scope_run(|| spring(0.0f32, SpringConfig::new(180.0, 12.0)));

        a.animate_to_with(10.0, (Duration::from_millis(32), MotionEasing::Linear));
        for _ in 0..10 {
            rt.advance_animations(FRAME);
        }
        assert!(!a.is_animating(), "the role launch has finished");

        a.animate_to(110.0);
        let mut max = f32::MIN;
        for _ in 0..600 {
            rt.advance_animations(FRAME);
            max = max.max(a.value_signal().peek());
            if !a.is_animating() {
                break;
            }
        }
        assert!(
            max > 110.5,
            "the plain launch must still integrate the spring (overshoot past 110); max = {max}"
        );
    });
}
