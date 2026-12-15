//! Constructing a `LocaleService` value does not publish it; installing does.
//!
//! The defect this pins: `LocaleService::new` published its signals into the
//! process-global locale slots, so building a service just to inspect it (or to
//! hand it to the install seam a moment later) silently replaced the app's
//! global strings and format locale. Publication is the install seam's job.
//!
//! Observable: the process-global `strings_locale_signal()` /
//! `format_locale_signal()` handles (compared by signal id) before and after
//! `LocaleService::new`, and after `publish_locale_service`.

use openapp_geo::Locale;
use openapp_i18n::{
    format_locale_signal, install_locale_service, publish_locale_service, strings_locale_signal,
    LocaleService,
};
use openapp_signals::SignalScope;
use openapp_test_worker::on_main;

fn reset_locale_slots() {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
        .expect("register locale owner");
    registry
        .reset_selected(&["openapp_i18n::locale_service::signals"])
        .expect("reset locale slots");
}

#[test]
fn new_leaves_the_installed_service_in_place() {
    on_main(|| {
        reset_locale_slots();
        SignalScope::new().run(|| {
            let installed = install_locale_service(Locale::EN_US);
            let strings_before = strings_locale_signal().map(|s| s.id());
            let format_before = format_locale_signal().map(|s| s.id());
            assert_eq!(strings_before, Some(installed.strings_locale_signal().id()));

            let inspected = LocaleService::new(Locale::FR);
            assert_eq!(inspected.strings_locale_signal().peek(), Locale::FR);

            assert_eq!(
                strings_locale_signal().map(|s| s.id()),
                strings_before,
                "LocaleService::new must not replace the installed strings locale"
            );
            assert_eq!(
                format_locale_signal().map(|s| s.id()),
                format_before,
                "LocaleService::new must not replace the installed format locale"
            );
            assert_eq!(
                strings_locale_signal().map(|s| s.peek()),
                Some(Locale::EN_US)
            );

            publish_locale_service(&inspected);
            assert_eq!(
                strings_locale_signal().map(|s| s.id()),
                Some(inspected.strings_locale_signal().id()),
                "publishing is what makes a constructed service the global one"
            );
        });
        reset_locale_slots();
    });
}

#[test]
fn new_on_an_empty_process_publishes_nothing() {
    on_main(|| {
        reset_locale_slots();
        SignalScope::new().run(|| {
            let _service = LocaleService::new(Locale::DE);
            assert!(
                strings_locale_signal().is_none(),
                "no install, no global strings locale"
            );
            assert!(
                format_locale_signal().is_none(),
                "no install, no global format locale"
            );
        });
        reset_locale_slots();
    });
}
