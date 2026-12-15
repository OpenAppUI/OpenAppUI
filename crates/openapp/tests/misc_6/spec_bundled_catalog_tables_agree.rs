//! The two bundled catalog tables name the same locales in the same order,
//! source language first, and every document string is in the catalogs.

use openapp::{BUNDLED_SCENE_CATALOGS, BUNDLED_WIDGET_CATALOGS};

fn locales(table: &[(&'static str, &'static str)]) -> Vec<&'static str> {
    table.iter().map(|(locale, _)| *locale).collect()
}

#[test]
fn the_scene_and_widget_tables_list_their_locales_alike() {
    assert_eq!(
        locales(BUNDLED_SCENE_CATALOGS),
        locales(BUNDLED_WIDGET_CATALOGS)
    );
    assert_eq!(BUNDLED_WIDGET_CATALOGS[0].0, "en-US");
}

#[test]
fn every_locale_carries_the_document_strings() {
    const KEYS: [&str; 13] = [
        "document-action-save",
        "document-action-save-as",
        "document-close-title",
        "document-close-save",
        "document-close-discard",
        "document-close-cancel",
        "document-untitled",
        "document-error-busy",
        "document-error-unsettled",
        "document-error-retired",
        "document-error-stale",
        "document-error-no-location",
        "document-error-external-change",
    ];
    for (locale, source) in BUNDLED_WIDGET_CATALOGS {
        for key in KEYS {
            let defined = source.lines().any(|line| {
                line.strip_prefix(key)
                    .is_some_and(|rest| rest.trim_start().starts_with('='))
            });
            assert!(defined, "{locale} defines {key}");
        }
    }
}
