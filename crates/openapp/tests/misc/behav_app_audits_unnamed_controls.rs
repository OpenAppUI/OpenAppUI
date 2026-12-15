//! **App code audits its windows for unnamed controls.**
//!
//! The accessibility audit (every published interactive control whose
//! accessible name is missing or empty) was documented as a public test-time
//! helper, but it took the per-window runtime, which is not app API: an app
//! that depends on `openapp` alone had no programmatic audit. The door is
//! `WidgetApp::a11y_audit(window)`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp::{column, toggle_button, AxRole, Signal, WidgetApp, WindowId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_test_worker::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(openapp::install_default_factories);
}

fn ticks(harness: &mut HeadlessHarness<WidgetApp>, n: usize) {
    for _ in 0..n {
        let _ = harness.tick();
    }
}

#[test]
fn the_app_audit_names_exactly_the_unnamed_interactive_control() {
    on_main(|| {
        install_defaults();
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column()
                    .child(toggle_button("", Signal::new(false)))
                    .child(toggle_button("Bold", Signal::new(false))),
            )
        });
        let mut harness = openapp_widgets_testkit::MountSpec::new(DEFAULT_SIZE)
            .unpainted()
            .install(app);
        ticks(&mut harness, 3);
        let flagged = harness.app().a11y_audit(WindowId::MAIN);
        assert_eq!(
            flagged.iter().map(|(_, role)| *role).collect::<Vec<_>>(),
            vec![AxRole::Button],
            "the empty-label toggle is the one unnamed interactive control; the named one is not flagged"
        );
        assert!(
            harness
                .app()
                .a11y_audit(WindowId::from_raw(
                    std::num::NonZeroU64::new(7).expect("non-zero")
                ))
                .is_empty(),
            "a window the app does not have has nothing to audit"
        );
    });
}
