//! `WidgetApp::notifications` / `WidgetApp::power` hand out the services the
//! app INSTALLED, and both observable streams are read-only.
//!
//! Off the macOS main thread (where every headless test runs) the host
//! services cannot register, and both doors answer `None`, as documented.
//! Elsewhere they answer `Some`, and two handles share ONE registered backend:
//! the action stream (and the power state) the second handle reads is the
//! first handle's signal, not a second registration's.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

use openapp::{NotificationService, PowerService, PowerState, WidgetApp};

#[test]
fn the_doors_hand_out_the_installed_services() {
    openapp_test_worker::on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Services")));
        if cfg!(target_os = "macos") {
            assert!(
                app.notifications().is_none(),
                "off the macOS main thread the notification door is None"
            );
            assert!(
                app.power().is_none(),
                "off the macOS main thread the power door is None"
            );
            return;
        }
        let first = app
            .notifications()
            .expect("a non-macOS host always constructs its notification service");
        let second = app.notifications().expect("the door answers every call");
        assert_eq!(
            first.action_signal().id(),
            second.action_signal().id(),
            "both handles observe the ONE installed service's action stream"
        );
        if let Some(power) = app.power() {
            let again = app.power().expect("the door answers every call");
            assert_eq!(
                power.state_signal().id(),
                again.state_signal().id(),
                "one installed power service"
            );
            assert_eq!(
                power.state_signal().get(),
                PowerState::Active,
                "a fresh app is awake"
            );
        }
    });
}
