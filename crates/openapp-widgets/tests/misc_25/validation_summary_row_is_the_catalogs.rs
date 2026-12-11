//! A validation summary row is named by the catalog.
//!
//! The row joins a field's label and its message. The order and the
//! separator belong to the language, so the join is a catalog message
//! (`form-validation-summary-row`), not a format string in the widget.
use crate::common::on_main;
use openapp_geo::{Locale, Size};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{form_validation_summary, FieldTarget, FormIssue};
use openapp_widgets_testkit::MountSpec;

fn reset_locale() {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
        .expect("register locale owner");
    registry
        .reset_selected(&["openapp_i18n::locale_service::signals"])
        .expect("reset locale after teardown");
}

/// The names the summary of one issue publishes under `locale`.
fn row_names(locale: Locale) -> Vec<String> {
    openapp_widgets::install_bundled_widget_catalog();
    let _svc = openapp_i18n::install_locale_service(locale);
    let issues = Signal::new_shared_payload(vec![FormIssue::error(
        "name",
        "Name",
        "Required",
        FieldTarget::new(),
    )]);
    let app = WidgetApp::new(move || WidgetApp::root(form_validation_summary(issues.read_only())));
    let mut h = MountSpec::new(Size {
        width: 400.0,
        height: 200.0,
    })
    .install(app);
    h.tick_until_idle();
    let names = h
        .ax_hits()
        .into_iter()
        .filter_map(|hit| hit.announced_label)
        .collect();
    drop(h);
    reset_locale();
    names
}

#[test]
fn the_row_is_composed_by_the_catalog_of_the_language() {
    on_main(|| {
        // The spoken name is the composed row without the direction isolates
        // the catalog puts around each part of the visible one.
        let english = row_names(Locale::EN_US);
        assert!(
            english.iter().any(|name| name == "Name: Required"),
            "en-US row: {english:?}"
        );
        // Japanese joins with a full-width colon and no space.
        let japanese = row_names(Locale::JA);
        assert!(
            japanese.iter().any(|name| name == "Name：Required"),
            "ja row: {japanese:?}"
        );
    });
}
