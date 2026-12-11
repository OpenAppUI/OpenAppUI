//! **An app built as another window keeps its window-scoped state on THAT
//! window** (card `w6-06a`).
//!
//! `WidgetApp::new_as(7, …)` declares the app's window; every piece of state
//! the widget app keys by window must use it: the menu bar is registered for
//! window 7 (not `MAIN`, which this app does not own), and the testkit's
//! `main_runtime` returns window 7's runtime. Before w6-06a the menu bar went to
//! `MAIN` and `main_runtime` panicked on a missing `MAIN` runtime.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::{MenuPolicy, WindowId};
use openapp_platform_services::{menu::registry, set_menu_policy, MenuDef, MenuItem};
use openapp_widget::WidgetApp;
use openapp_widgets::text;

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 200.0,
    height: 120.0,
};

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural-identity; mechanism=window-keyed widget-app state reads the app's declared window
#[test]
fn a_window_7_app_registers_its_menu_bar_and_runtime_on_7() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::menu::policy"])
                .expect("reset after fixture teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
        set_menu_policy(MenuPolicy::Drawn).expect("policy");
        let seven = WindowId::from_raw(NonZeroU64::new(7).expect("non-zero"));
        let def = MenuDef::new("Seven", vec![MenuItem::disabled("Item")]);
        let app = WidgetApp::new_as(seven, || WidgetApp::root(text("seven"))).with_menu_bar(def);
        let mut failures = Vec::new();
        if registry::get_menu_bar(seven).is_none() {
            failures.push("the menu bar is not registered for window 7".to_string());
        }
        if registry::get_menu_bar(WindowId::MAIN).is_some() {
            failures.push(
                "the menu bar was registered for MAIN, a window this app does not own".to_string(),
            );
        }
        let h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            openapp_widgets_testkit::main_runtime(&h).root().is_some()
        })) {
            Ok(true) => {}
            Ok(false) => failures.push("main_runtime returned a runtime with no root".into()),
            Err(_) => failures
                .push("main_runtime panicked: it looked up MAIN, not the harness's window".into()),
        }
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::menu::policy"])
                .expect("reset after fixture teardown")
        };
        assert!(
            failures.is_empty(),
            "[w6-06a identity]\n{}",
            failures.join("\n")
        );
    });
}
