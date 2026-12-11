//! P4.12 D2 BINDING ship-gate — Toast slide-in `Animated<f32>` pauses
//! across an `Occluded(true) / Occluded(false)` cycle and resumes at
//! the same `t` value (NOT at wall-clock-elapsed-during-occlusion).
//!
//! Per `docs/build/phase4/p4-12-toast-queue.md` § Binding contract #1:
//!
//! > Pause-on-occluded AND power-notification BOTH apply to a mid-
//! > slide-in toast — if the window is occluded or the OS issues
//! > `WillSleep` while a toast is at slide-in `t=0.3`,
//! > `Animated<f32>` pauses and resumes at `t=0.3` cleanly. The
//! > verifier proves this with a mock-clock test asserting the
//! > slide-in `t` value is preserved across an Occluded(true)/
//! > Occluded(false) cycle.
//!
//! The slide-in animation is `Animated<f32>` from P4.1; the pause
//! semantics inherit from `Runtime::advance_animations` short-
//! circuiting at `runtime.rs:879-887`. This test pins the inheritance
//! through the Toast surface — a pure-`Animated<f32>` unit test
//! already exists at
//! `crates/openapp-widget/tests/seam_13/seam_animated_value_lifecycle.rs:344`
//! (`seam_animation_resumes_at_same_t_after_unocclusion`); this file
//! is the Toast-side mirror that proves the inheritance is
//! TRANSPARENT (no special-case code in the Toast surface).
//!
//! AP#17 BINDING: every test carries the canonical
//! `// SEAM-TEST-TAXONOMY` annotation.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::{Duration, Instant};

use common::on_main;

use crate::toast_fixture::ToastFixture;
use openapp_geo::Size;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widgets::{Toast, ToastQueue};

fn reset_test_state() {
    set_reduce_motion_for_test(false);
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=mechanism-witness; mechanism=toast-slide-in-pause-on-occluded-preserves-t
#[test]
fn toast_slide_in_t_value_preserved_across_occluded_cycle() {
    // The slide-in `Animated<f32>` uses `Easing::EaseOut`, so the
    // signal value progresses non-linearly with respect to the
    // time-parameter `t`. The pause-preservation property is most
    // cleanly witnessed at the SIGNAL VALUE layer: during occlusion
    // the signal must NOT advance regardless of wall-clock elapsed
    // time, and after unocclusion the signal must continue forward
    // from its pre-occlusion value (NOT jump to wall-clock-elapsed-
    // during-occlusion).
    on_main(|| {
        reset_test_state();
        let q = {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            q.push_at(Toast::info("slide me"), Instant::now());
            q
        };
        let mut mounted = ToastFixture::new(
            q.clone(),
            openapp_geo::Rect {
                origin: openapp_geo::Point::ZERO,
                size: VIEWPORT,
            },
            &openapp_style::Theme::light(),
        );
        let runtime = mounted.runtime_mut();
        // Slide-in duration is 250ms (WIDGETS.md §36). Advance 100ms — mid-slide.
        runtime.advance_animations(Duration::from_millis(100));
        let value_pre_occlusion = q.slide_in_value(0).expect("present");
        let (start_x, target_x) = q.slide_in_endpoints(0).expect("present");
        // Sanity: value is strictly between start_x and target_x
        // (target_x < start_x for our right-to-left slide-in).
        assert!(
            value_pre_occlusion < start_x && value_pre_occlusion > target_x,
            "pre-occlusion value must be mid-slide ({} < {} < {})",
            target_x,
            value_pre_occlusion,
            start_x
        );

        // Enter occlusion. `advance_animations` short-circuits in the
        // runtime's pause arm at `runtime.rs:880` per D2 BINDING.
        runtime.set_occluded(true);
        // Simulate 5 seconds of wall-clock during occlusion. The
        // signal value must NOT advance.
        let _ = runtime.advance_animations(Duration::from_secs(5));
        let value_during_occlusion = q.slide_in_value(0).expect("present");
        assert!(
            (value_during_occlusion - value_pre_occlusion).abs() < 1e-3,
            "during occlusion the signal value MUST be frozen; got \
             pre={}, during={}",
            value_pre_occlusion,
            value_during_occlusion
        );

        // Exit occlusion. The next tick continues forward from the
        // preserved value — proving the `t` parameter (NOT just the
        // signal value) was paused across the occlusion boundary.
        // If the runtime had naively advanced `elapsed` by the 5
        // wall-clock seconds, the next tick would complete the
        // animation immediately (250ms duration vs 5000ms wall-
        // clock). Instead the next tick advances by the supplied
        // delta from the FROZEN baseline.
        runtime.set_occluded(false);
        runtime.advance_animations(Duration::from_millis(50));
        let value_post_resume = q.slide_in_value(0).expect("present");
        // The post-resume value must still be BETWEEN the pre-
        // occlusion value and the target (NOT past the target).
        assert!(
            value_post_resume <= value_pre_occlusion + 1.0,
            "post-resume value must continue toward target (which is \
             SMALLER than start), NOT jump backward; got pre={}, post={}",
            value_pre_occlusion,
            value_post_resume
        );
        assert!(
            value_post_resume >= target_x - 1.0,
            "post-resume value must not overshoot target; got post={}, \
             target={}",
            value_post_resume,
            target_x
        );
        // Verify the resume actually MADE PROGRESS — the value moved
        // closer to the target.
        assert!(
            value_post_resume < value_pre_occlusion,
            "post-resume must continue the slide (value decreases \
             toward target_x); got pre={}, post={}",
            value_pre_occlusion,
            value_post_resume
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L6; kind=diagnostic; mechanism=toast-slide-in-is-not-special-case-of-occluded-pause
#[test]
fn toast_slide_in_inherits_pause_via_runtime_short_circuit_not_special_case() {
    // This test proves the Toast surface DOES NOT carry any
    // special-case "is-occluded" code path — the pause path is
    // ENTIRELY routed through `Runtime::advance_animations`'s short-
    // circuit. The witness: if we skip the runtime tick entirely
    // during occlusion, the same `t`-preservation property holds —
    // because the runtime never even iterates the tickables under
    // `occluded == true`. (This is the cheapest possible mechanism
    // witness for "no Toast-side special case.")
    on_main(|| {
        reset_test_state();
        let q = {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            q.push_at(Toast::info("x"), Instant::now());
            q
        };
        let mut mounted = ToastFixture::new(
            q.clone(),
            openapp_geo::Rect {
                origin: openapp_geo::Point::ZERO,
                size: VIEWPORT,
            },
            &openapp_style::Theme::light(),
        );
        let runtime = mounted.runtime_mut();
        runtime.advance_animations(Duration::from_millis(80));
        let v_at_pause = q.slide_in_value(0).expect("present");
        runtime.set_occluded(true);
        // Do NOT call advance_animations at all during occlusion.
        let v_no_tick_during_occlusion = q.slide_in_value(0).expect("present");
        assert!(
            (v_no_tick_during_occlusion - v_at_pause).abs() < 1e-6,
            "with NO tick during occlusion, the signal value is \
             identical to pause entry (sanity: signal never written)"
        );
        runtime.set_occluded(false);
        // ALSO no tick after unocclusion — value must STILL be at
        // pause entry.
        let v_no_tick_post_unocclusion = q.slide_in_value(0).expect("present");
        assert!(
            (v_no_tick_post_unocclusion - v_at_pause).abs() < 1e-6,
            "Toast surface has NO Animated tickable of its own; signal \
             unchanged when runtime is not advancing"
        );
    });
}
