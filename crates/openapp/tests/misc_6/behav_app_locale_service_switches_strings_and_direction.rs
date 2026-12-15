//! An in-app language switch through `WidgetApp::locale_service` moves the
//! strings AND the direction of every `Auto` window.
//!
//! Before the door existed, the only public way to switch language was to
//! install a second `LocaleService`: strings followed it, but window direction
//! stayed bound to the hidden service `WidgetApp::new` built, so an Arabic
//! switch left the window left-to-right. Pinned here: the app's own service,
//! switched to Arabic, turns the strings Arabic and the `Auto` window
//! right-to-left; switched back, both return.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp::{button, column, LayoutDirection, Locale, WidgetApp, BUNDLED_WIDGET_CATALOGS};
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_test_worker::on_main;

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

fn direction(h: &HeadlessHarness<WidgetApp>) -> LayoutDirection {
    h.app()
        .inner()
        .runtime(WindowId::MAIN)
        .expect("the main window has a runtime")
        .direction()
}

fn cancel_label() -> String {
    openapp_i18n::translate("form-dialog-cancel", &openapp_i18n::TranslationArgs::new())
        .into_owned()
}

#[test]
fn the_apps_own_service_switches_strings_and_auto_window_direction() {
    on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(column().child(button("Alpha"))))
            .translations(&[BUNDLED_WIDGET_CATALOGS]);
        let language = app.locale_service();
        let spec = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 300.0,
        })
        .unpainted();
        let mut h = spec.install(app);
        h.env().set_system_locales(vec![locale("en-US")]);
        {
            let _ = h.now();
            for _ in 0..3 {
                let _ = h.tick();
            }
        }
        let english = cancel_label();
        let mut failures = Vec::new();
        if direction(&h) != LayoutDirection::Ltr {
            failures.push(format!(
                "English start: direction {:?}, want Ltr",
                direction(&h)
            ));
        }

        language.set_locale(locale("ar"));
        {
            let _ = h.now();
            for _ in 0..3 {
                let _ = h.tick();
            }
        }
        if direction(&h) != LayoutDirection::Rtl {
            failures.push(format!(
                "after set_locale(ar): direction {:?}, want Rtl",
                direction(&h)
            ));
        }
        let arabic = cancel_label();
        if arabic == english {
            failures.push(format!(
                "after set_locale(ar): the strings stayed `{arabic}`"
            ));
        }

        language.set_locale(locale("en-US"));
        {
            let _ = h.now();
            for _ in 0..3 {
                let _ = h.tick();
            }
        }
        if direction(&h) != LayoutDirection::Ltr {
            failures.push(format!(
                "back to en-US: direction {:?}, want Ltr",
                direction(&h)
            ));
        }
        if cancel_label() != english {
            failures.push(format!(
                "back to en-US: the strings read `{}`",
                cancel_label()
            ));
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}
