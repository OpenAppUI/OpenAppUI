//! Reactive work must reach a normal frame even when it has no widget readers.
//! Drive the live scheduling gates; never manually flush after a notification.
use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::app::{App, NextWake};
use openapp_platform::WindowId;
use openapp_platform_services::{PowerService, PowerState};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::text;
use openapp_widgets_testkit::on_main;

struct Power(Signal<PowerState>);
impl openapp_platform_services::ServiceSealForTest for Power {}
impl PowerService for Power {
    fn state_signal(&self) -> openapp_signals::ReadSignal<PowerState> {
        self.0.read_only()
    }

    fn backend_kind(&self) -> openapp_platform_services::ServiceBackendKind {
        openapp_platform_services::ServiceBackendKind::Noop
    }
}

#[test]
fn sleep_wake_effect_is_serviced_without_a_widget_subscriber() {
    on_main(|| {
        let mut h = {
            let __w606_mount_app = WidgetApp::new(|| WidgetApp::root(text("Idle")));
            let __w606_mount_size = Size {
                width: 400.0,
                height: 300.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let power = Power(Signal::new(PowerState::Active));
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .install_power_service(&power);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(matches!(h.app_mut().about_to_wait(), NextWake::Idle));
        assert!(!h.app().window_needs_redraw(WindowId::MAIN));

        for (state, paused) in [(PowerState::WillSleep, true), (PowerState::DidWake, false)] {
            power.0.set(state);
            let frame = h.advance_live(Duration::ZERO);
            assert!(
                frame.painted,
                "effect-only power notification must schedule its flush frame"
            );
            assert_eq!(
                h.app().runtime(WindowId::MAIN).unwrap().animations_paused(),
                paused
            );
            for _ in 0..3 {
                let settled = h.advance_live(Duration::ZERO);
                assert!(
                    matches!(settled.wake, NextWake::Idle),
                    "notification must not leave an immediate-wake loop"
                );
                assert!(
                    !settled.painted,
                    "settled power state must not keep painting"
                );
            }
        }
    });
}
