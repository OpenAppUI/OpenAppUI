//! A catalog root that does not exist is an error, not an empty catalog.
//!
//! `FluentTranslator::from_bundles` / `from_roots` used to walk up through a
//! missing root and treat it like a root that ships no catalog for the locale:
//! `Ok`, no messages, and the UI shows raw message keys. A typo in the path is
//! then silent. The contract pinned here:
//!
//! - a root that does not exist returns `I18nError::MissingCatalogDir` naming
//!   that root;
//! - a root that exists but ships no folder for one of the requested locales
//!   stays `Ok` (a root need not ship every locale).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::Locale;
use openapp_i18n::{FluentTranslator, I18nError};

fn write_ftl(root: &std::path::Path, locale: &str, body: &str) {
    let dir = root.join(locale);
    std::fs::create_dir_all(&dir).expect("create locale dir");
    std::fs::write(dir.join("app.ftl"), body).expect("write ftl");
}

#[test]
fn from_bundles_on_a_missing_root_names_the_missing_root() {
    let base = tempfile::tempdir().expect("tempdir");
    let typo = base.path().join("i18m");
    match FluentTranslator::from_bundles(&[Locale::EN_US], &typo) {
        Ok(_) => panic!("a catalog root that does not exist must not load as an empty catalog"),
        Err(I18nError::MissingCatalogDir { path }) => assert_eq!(path, typo),
        Err(other) => panic!("expected MissingCatalogDir for {typo:?}, got {other:?}"),
    }
}

#[test]
fn from_roots_with_one_missing_root_names_that_root() {
    let base = tempfile::tempdir().expect("tempdir");
    let present = base.path().join("app");
    write_ftl(&present, "en-US", "hello = Hello\n");
    let missing = base.path().join("crate-typo");
    match FluentTranslator::from_roots(&[Locale::EN_US], &[&present, &missing]) {
        Ok(_) => panic!("one missing root among present ones must still be reported"),
        Err(I18nError::MissingCatalogDir { path }) => assert_eq!(path, missing),
        Err(other) => panic!("expected MissingCatalogDir for {missing:?}, got {other:?}"),
    }
}

#[test]
fn a_present_root_without_a_requested_locale_folder_stays_ok() {
    let base = tempfile::tempdir().expect("tempdir");
    let root = base.path().join("i18n");
    write_ftl(&root, "en-US", "hello = Hello\n");
    assert!(
        FluentTranslator::from_bundles(&[Locale::EN_US, Locale::AR], &root).is_ok(),
        "a root that exists but ships no `ar` folder is not an error"
    );
}
