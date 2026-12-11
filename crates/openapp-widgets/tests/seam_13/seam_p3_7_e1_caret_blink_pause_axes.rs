//! Caret blink pause-discipline (focus-gated-blink rewrite) — the
//! focus-gated 500 ms blink INTERVAL must not fire while the runtime is
//! occluded or power-paused, and must resume when both clear.
//!
//! ## History
//!
//! P3.7.17 originally pinned these axes against the blink-as-`AnimationTickable`
//! driven by `Runtime::advance_animations`, whose top-of-fn occluded/power
//! short-circuits froze the tick. The focus-gated-blink rewrite RETIRED the
//! blink from the animation registry; it is now a 500 ms INTERVAL armed on
//! focus-gain and driven by `Runtime::advance_intervals_at`. That method has the
//! SAME two pause short-circuits (occluded `runtime.rs` advance_intervals_at (1),
//! power-paused (2)), so the pause contract SURVIVES — this file re-pins it
//! against the new driver, through a REAL focused field.
//!
//! ## What this pins
//!
//! A FOCUSED text field's caret `visible` Signal must NOT toggle while the
//! window is occluded / power-paused (the framework must not burn CPU blinking a
//! caret in a backgrounded / sleeping window), and must resume toggling once
//! both axes clear.
//!
//! ## AP#18 load-bearing analysis
//!
//! Revert either short-circuit at the top of `advance_intervals_at` → the blink
//! interval fires while paused → the `visible` Signal toggles → the
//! "no-toggle-while-paused" assertions flip RED.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_platform_services::{MockPowerService, PowerState};
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};
const PERIOD: Duration = Duration::from_millis(500);

/// Build a focused TextField app and return (harness, caret-visible signal).
/// Focuses the field through the production click path so the blink arms.
fn focused_field_app() -> (
    HeadlessHarness<WidgetApp>,
    openapp_signals::ReadSignal<bool>,
) {
    openapp_text::install_default_text_model_registry_factory();
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        "hello".to_string(),
    )));
    let handle = builder.handle();
    let field = builder.build();
    let body = || WidgetApp::root(column().child(text("label")).child(field));
    let app = WidgetApp::new_once(body);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let field_id = handle.widget_id().expect("field minted a WidgetId");
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = field_id;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let field_id: WidgetId = __w606_input_1;

        let snap = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .bounds_snapshot_for_test();
        let rect = snap
            .iter()
            .find(|(i, _)| *i == field_id)
            .map(|(_, r)| *r)
            .expect("field laid out");
        let native = h.widget_bounds(field_id).expect("field native bounds");
        let c = openapp_geo::space::Point::new(
            native.origin.x + native.size.width / 2.0,
            native.origin.y + native.size.height / 2.0,
        );
        let _ = h.click_at(c);
        rect
    };

    let caret = handle.caret().expect("focused field has a Caret");
    let visible = caret.visible_signal();
    (h, visible)
}

/// Drive `n` blink periods, returning whether the `visible` signal toggled at
/// any point relative to its starting value.
fn advance_observe_toggle(
    h: &mut HeadlessHarness<WidgetApp>,
    visible: &openapp_signals::ReadSignal<bool>,
    n: usize,
) -> bool {
    let v0 = visible.peek();
    let mut toggled = false;
    for _ in 0..n {
        let _ = h.advance(PERIOD);
        if visible.peek() != v0 {
            toggled = true;
        }
    }
    toggled
}

// ─── Tests ────────────────────────────────────────────────────────────

#[test]
fn caret_blink_does_not_toggle_while_occluded() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let (mut h, visible) = focused_field_app();

        // Sanity: while NOT occluded the blink toggles (the discriminator —
        // proves the no-toggle below is the occlusion, not a dead blink).
        assert!(
            advance_observe_toggle(&mut h, &visible, 4),
            "pre-condition: a focused field's caret must blink while not occluded"
        );

        // Reset solid, occlude, drive periods → must NOT toggle.
        h.app().runtime(WindowId::MAIN).unwrap().set_occluded(true);
        let toggled = advance_observe_toggle(&mut h, &visible, 4);
        assert!(
            !toggled,
            "occluded: the focus-gated blink interval must NOT fire — \
             advance_intervals_at short-circuits on self.occluded.get() before \
             ticking the registry, so the caret does not blink in a backgrounded \
             window."
        );
    });
}

#[test]
fn caret_blink_resumes_toggling_after_unocclusion() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let (mut h, visible) = focused_field_app();

        h.app().runtime(WindowId::MAIN).unwrap().set_occluded(true);
        assert!(
            !advance_observe_toggle(&mut h, &visible, 4),
            "during occlusion the blink must not toggle"
        );

        h.app().runtime(WindowId::MAIN).unwrap().set_occluded(false);
        assert!(
            advance_observe_toggle(&mut h, &visible, 4),
            "post-unocclusion: the blink interval resumes firing → the caret \
             blinks again"
        );
    });
}

#[test]
fn caret_blink_does_not_toggle_while_power_will_sleep() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let (mut h, visible) = focused_field_app();

        let power = MockPowerService::new();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .install_power_service(&power);

        // Discriminator: blinks before sleep.
        assert!(
            advance_observe_toggle(&mut h, &visible, 4),
            "pre-condition: blinks while awake"
        );

        power.trigger(PowerState::WillSleep);
        openapp_signals::SignalRuntime::flush();
        assert!(
            h.app().runtime(WindowId::MAIN).unwrap().is_power_paused(),
            "post-WillSleep+flush: runtime must be power-paused"
        );

        let toggled = advance_observe_toggle(&mut h, &visible, 4);
        assert!(
            !toggled,
            "power-paused: the blink interval must NOT fire — \
             advance_intervals_at short-circuits on self.power_paused.get(). \
             Closes the sleep-mode CPU regression: the caret must not blink + \
             repaint through the system sleep window."
        );
    });
}

#[test]
fn caret_blink_resumes_toggling_after_power_did_wake() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let (mut h, visible) = focused_field_app();

        let power = MockPowerService::new();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .install_power_service(&power);

        power.trigger(PowerState::WillSleep);
        openapp_signals::SignalRuntime::flush();
        assert!(
            !advance_observe_toggle(&mut h, &visible, 4),
            "power-paused: no blink"
        );

        power.trigger(PowerState::DidWake);
        openapp_signals::SignalRuntime::flush();
        assert!(
            !h.app().runtime(WindowId::MAIN).unwrap().is_power_paused(),
            "post-DidWake: power-paused must clear"
        );

        assert!(
            advance_observe_toggle(&mut h, &visible, 4),
            "post-DidWake: the blink interval resumes firing"
        );
    });
}

#[test]
fn caret_blink_symmetric_resume_requires_both_clear() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let (mut h, visible) = focused_field_app();

        let power = MockPowerService::new();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .install_power_service(&power);

        // Both pause sources active.
        h.app().runtime(WindowId::MAIN).unwrap().set_occluded(true);
        power.trigger(PowerState::WillSleep);
        openapp_signals::SignalRuntime::flush();
        assert!(h.app().runtime(WindowId::MAIN).unwrap().is_occluded());
        assert!(h.app().runtime(WindowId::MAIN).unwrap().is_power_paused());

        assert!(
            !advance_observe_toggle(&mut h, &visible, 4),
            "BOTH paused: no blink"
        );

        // Release ONLY occluded — power still paused → still no blink.
        h.app().runtime(WindowId::MAIN).unwrap().set_occluded(false);
        assert!(
            h.app().runtime(WindowId::MAIN).unwrap().is_power_paused(),
            "power axis independent (D2 BINDING) — still paused"
        );
        assert!(
            !advance_observe_toggle(&mut h, &visible, 4),
            "after releasing ONLY occluded (power still paused): the blink must \
             STILL be frozen — the power short-circuit keeps the interval from \
             firing."
        );

        // Release the OTHER — both cleared → blink resumes.
        power.trigger(PowerState::DidWake);
        openapp_signals::SignalRuntime::flush();
        assert!(!h.app().runtime(WindowId::MAIN).unwrap().is_power_paused());
        assert!(
            advance_observe_toggle(&mut h, &visible, 4),
            "BOTH cleared: ONLY when occluded=false AND power_paused=false does \
             the blink interval resume firing."
        );
    });
}
