//! U4-14: direct menu registration joins the platform close lifetime.
#![forbid(unsafe_code)]
use openapp_platform::{window::notify_window_close_observers_for_test_support, WindowId};
use openapp_platform_services::{menu::registry, MenuDef, MenuItem};
use openapp_test_worker::on_main;
use std::{cell::Cell, num::NonZeroU64, rc::Rc};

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

// SEAM-TEST-TAXONOMY: cell=U4-14 × L7; kind=mechanism-witness; mechanism=direct and replacement registration install the same close observer; keyed retirement releases the final menu-data capture, preserves another window and tolerates repeated or unknown close notifications
#[test]
fn u414_direct_registration_releases_captures_only_for_the_closed_window() {
    on_main(|| {
        reset();
        registry::register_menu_bar(WindowId::MAIN, MenuDef::new("Survivor", vec![]));
        let before_secondary = registry::entry_count_for_test();
        registry::register_menu_bar(secondary(), MenuDef::new("Replaced", vec![]));
        let owned = Rc::new(Cell::new(0));
        let weak = Rc::downgrade(&owned);
        registry::register_menu_bar(
            secondary(),
            MenuDef::new(
                "Replacement",
                vec![
                    // Row listeners belong to their subscription owner; menu-owned label data
                    // carries the same registry close/replacement lifetime witness.
                    MenuItem::item(
                        openapp_signals::MaybeSignal::computed(move || {
                            if owned.get() == 0 {
                                "Retained".to_owned()
                            } else {
                                "Updated".to_owned()
                            }
                        }),
                        None,
                        "test.u414.retained",
                        openapp_signals::Event::new(),
                    ),
                ],
            ),
        );
        assert_eq!(
            registry::entry_count_for_test(),
            before_secondary + 1,
            "re-install replaces the entry rather than growing it"
        );
        assert!(
            weak.upgrade().is_some(),
            "the live menu owns its data capture"
        );
        notify_window_close_observers_for_test_support(secondary());
        assert!(
            weak.upgrade().is_none(),
            "[U4-14] closed menu retains its data capture after platform teardown"
        );
        assert_eq!(registry::entry_count_for_test(), before_secondary);
        notify_window_close_observers_for_test_support(secondary());
        notify_window_close_observers_for_test_support(WindowId::from_raw(
            NonZeroU64::new(77).unwrap(),
        ));
        assert_eq!(
            registry::entry_count_for_test(),
            before_secondary,
            "repeated and untracked closes preserve the surviving entry"
        );
        assert!(registry::get_menu_bar(WindowId::MAIN).is_some());
        notify_window_close_observers_for_test_support(WindowId::MAIN);
    });
}
