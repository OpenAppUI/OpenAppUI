//! `animated(.., Easing::Spring(cfg))` sanitizes `cfg` exactly as `spring(..)`
//! does: one door for every spring. An undamped config must settle promptly on
//! its target, not only through the integrator's last-resort time cap.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_test_worker::on_main;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{animated, Easing, Runtime, SpringConfig};

/// Frames at 16 ms a sanitized spring settles well within (the default config
/// takes about 70); the 10 s integration cap would take about 625.
const SETTLE_BUDGET: usize = 400;

fn frames_to_settle(config: SpringConfig) -> Option<usize> {
    on_main(move || {
        set_reduce_motion_for_test(false);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let a = runtime.scope_run(|| {
            let a = animated(0.0f32, Duration::from_millis(300), Easing::Spring(config));
            a.animate_to(100.0);
            a
        });
        for frame in 0..4000 {
            runtime.advance_animations(Duration::from_millis(16));
            if !a.is_animating() {
                return Some(frame + 1);
            }
        }
        None
    })
}

#[test]
fn an_undamped_spring_through_animated_settles_promptly() {
    let frames = frames_to_settle(SpringConfig::new(170.0, 0.0));
    assert!(
        frames.is_some_and(|f| f <= SETTLE_BUDGET),
        "animated(.., Easing::Spring(damping 0)) must settle within {SETTLE_BUDGET} frames \
         like spring(..) does; settled after {frames:?}"
    );
}

#[test]
fn a_negative_damping_spring_through_animated_settles_promptly() {
    let frames = frames_to_settle(SpringConfig::new(170.0, -5.0));
    assert!(
        frames.is_some_and(|f| f <= SETTLE_BUDGET),
        "animated(.., Easing::Spring(damping -5)) must settle within {SETTLE_BUDGET} frames; \
         settled after {frames:?}"
    );
}
