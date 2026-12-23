//! A key the requested catalog lacks comes from another catalog of the same
//! language before any other language.
//!
//! An app that ships `de` and `en-GB` shows its British users English for a
//! word only `en-US` has, not German. The other catalogs stay the last resort
//! before the bundled `en-US`, in the app's own order.

use openapp_geo::Locale;
use openapp_i18n::{install_translator, tr, FluentTranslator, TranslationArgs};
use std::str::FromStr as _;

/// What `key` reads for an app whose catalogs are `catalogs`, `(tag, lines)`,
/// the requested one first.
fn read(catalogs: &[(&str, &str)], key: &str) -> String {
    let root = tempfile::tempdir().expect("tempdir");
    for (tag, lines) in catalogs {
        let dir = root.path().join(tag);
        std::fs::create_dir_all(&dir).expect("catalog dir");
        std::fs::write(dir.join("app.ftl"), lines).expect("catalog");
    }
    let tags: Vec<Locale> = catalogs
        .iter()
        .map(|(tag, _)| Locale::from_str(tag).expect("tag"))
        .collect();
    let translator = FluentTranslator::from_bundles(&tags, root.path()).expect("translator");
    install_translator(std::rc::Rc::new(translator));
    tr(key, &TranslationArgs::new()).into_owned()
}

#[test]
fn british_english_reads_american_english_before_german() {
    let catalogs = [
        ("en-GB", "colour = Colour\n"),
        ("de", "colour = Farbe\ncancel = Abbrechen\n"),
        ("en-US", "colour = Color\ncancel = Cancel\n"),
    ];
    assert_eq!(read(&catalogs, "colour"), "Colour");
    assert_eq!(read(&catalogs, "cancel"), "Cancel");
}

#[test]
fn austrian_german_reads_german_german_before_french() {
    let catalogs = [
        ("de-AT", "january = Jänner\n"),
        ("fr", "cancel = Annuler\n"),
        ("de-DE", "cancel = Abbrechen\n"),
        ("en-US", "cancel = Cancel\n"),
    ];
    assert_eq!(read(&catalogs, "cancel"), "Abbrechen");
}

/// The control: with no catalog of its own language left, the app's order holds.
#[test]
fn another_language_keeps_the_apps_order() {
    let catalogs = [
        ("de-AT", "january = Jänner\n"),
        ("fr", "cancel = Annuler\n"),
        ("en-US", "cancel = Cancel\n"),
    ];
    assert_eq!(read(&catalogs, "cancel"), "Annuler");
}
