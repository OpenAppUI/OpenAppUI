//! api-deref-removal step 7: `openapp::WidgetApp::new` installs the platform
//! defaults exactly once per app, and the bundle the app owns is the one its
//! bridges read.
//!
//! RED before the fix: `new` called `install_platform_defaults()` twice (each
//! under a comment saying "installed HERE, once") — the locale bridge read the
//! first bundle while the struct kept the second.
#![forbid(unsafe_code)]

use openapp::WidgetApp;
use openapp_platform_services::platform_defaults_install_count_for_test;
use openapp_test_worker::on_main;

// SEAM-TEST-TAXONOMY: cell=api-deref-removal step 7 × L4; kind=mechanism-witness; mechanism=a __test-support install counter in openapp-platform-services counts install_platform_defaults calls per WidgetApp::new
#[test]
fn widget_app_new_installs_the_platform_defaults_exactly_once() {
    on_main(|| {
        for app in 0..2 {
            let before = platform_defaults_install_count_for_test();
            let built = WidgetApp::new(|| WidgetApp::root(openapp::text("Once")));
            assert_eq!(
                platform_defaults_install_count_for_test() - before,
                1,
                "app {app}: WidgetApp::new must install the platform defaults exactly once"
            );
            drop(built);
        }
    });
}
