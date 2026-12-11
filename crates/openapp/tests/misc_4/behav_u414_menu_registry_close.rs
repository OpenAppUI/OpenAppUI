//! U4-14: the platform's actual close fan-out retires the menu definition.
//! RED-first: no fixture calls clear_menu_bar to supply the missing wiring.
#![forbid(unsafe_code)]

use openapp::{text, WidgetApp};
use openapp_platform::{
    headless_session::SessionHarness, input_session::InputSession,
    window::notify_window_close_observers_for_test_support, WindowConfig, WindowId,
};
use openapp_platform_services::{menu::registry, MenuDef, MenuItem};
use openapp_test_worker::on_main;
use std::num::NonZeroU64;

fn reset() {
    let mut resets = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        &mut resets,
        openapp_platform_services::__test_resets(),
    )
    .expect("register reset owners");
    resets
        .reset_selected(&[
            "openapp_platform_services::menu::policy",
            "openapp_platform_services::menu::registry",
        ])
        .expect("reset before fixture");
}

fn secondary() -> WindowId {
    WindowId::from_raw(NonZeroU64::new(42).expect("nonzero secondary id"))
}

// SEAM-TEST-TAXONOMY: cell=U4-14 × L7; kind=behavioural; mechanism=WidgetApp installs each window's menu and a recorded actual Closed event invokes the production platform observer fan-out, retiring only that window's menu and returning retained-entry count to its pre-open value
#[test]
fn u414_secondary_close_evicts_its_menu_and_preserves_main() {
    on_main(|| {
        reset();
        let installs = registry::install_count_for_test();
        let app = WidgetApp::new(|| WidgetApp::root(text("Menu lifetime")))
            .with_menu_bar(MenuDef::new("Lifetime", vec![MenuItem::disabled("File")]));
        let before_secondary = registry::entry_count_for_test();
        assert_eq!(before_secondary, 1, "the builder registers MAIN");
        let session = InputSession::parse(
            "input-session 1\n+0 open 1 320 180 scale 1\n+0 open 42 320 180 scale 1\n+0 close-request 42\n+0 closed 42\n"
        ).expect("valid multi-window lifetime session");
        let mut harness = SessionHarness::new(app);
        harness
            .replay(&session, |_| WindowConfig::default())
            .expect("replay close");
        assert!(
            registry::install_count_for_test() >= installs + 3,
            "builder, MAIN creation and secondary creation all install their definition"
        );
        assert!(
            harness.app().inner().runtime(secondary()).is_none(),
            "secondary runtime closed"
        );
        assert!(
            harness.physical_size(secondary()).is_none(),
            "secondary platform surface closed"
        );
        assert!(
            registry::get_menu_bar(secondary()).is_none(),
            "[U4-14] the closed secondary window still retains its MenuDef"
        );
        assert!(
            !registry::has_menu_bar(secondary()),
            "closed window has no drawn menu"
        );
        assert_eq!(
            registry::entry_count_for_test(),
            before_secondary,
            "[U4-14] retained-entry count must return to its pre-secondary value"
        );
        assert_eq!(
            registry::get_menu_bar(WindowId::MAIN)
                .expect("MAIN survives")
                .label
                .peek(),
            "Lifetime"
        );
        notify_window_close_observers_for_test_support(WindowId::MAIN);
    });
}

// SEAM-TEST-TAXONOMY: cell=U4-14 × L6; kind=diagnostic; mechanism=the lifetime fix preserves an actual mounted menu-bearing frame; dump samples this frame without advancing time
#[test]
fn u414_menu_lifetime_frame_for_look() {
    on_main(|| {
        reset();
        let app = WidgetApp::new(|| WidgetApp::root(text("Menu lifetime")))
            .with_menu_bar(MenuDef::new("Lifetime", vec![MenuItem::disabled("File")]));
        let mut harness = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 320.0,
            height: 180.0,
        })
        .unpainted()
        .install(app);
        let _ = harness.tick();
        openapp_widgets_testkit::dump(&mut harness, "u4-14-menu-lifetime")
            .expect("actual menu-bearing frame, layout and AX evidence");
        notify_window_close_observers_for_test_support(WindowId::MAIN);
    });
}
