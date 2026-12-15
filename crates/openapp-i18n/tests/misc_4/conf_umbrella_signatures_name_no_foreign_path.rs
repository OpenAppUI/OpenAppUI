//! The i18n surface on the umbrella names only types an app can spell and
//! ties the app to no ICU4X type.
//!
//! The observable is the rendered public-API baseline `api/openapp.txt`
//! (`cargo xtask api-baseline --write`), the one record of what `openapp::`
//! resolves.
//!
//! - **`CurrencyCode::new`** returned `openapp_i18n::error::Result<Self>`, an
//!   alias with no `openapp::` path. It returns `Result<Self, I18nError>`.
//! - **`PluralCategory`** had a public `From<icu_plurals::PluralCategory>`
//!   impl, which put an ICU4X type into the umbrella surface (an ICU4X
//!   breaking release would break the app API). The mapping is crate-private;
//!   `plural_category` is the one producer.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;

fn baseline() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn currency_code_new_names_its_error_type() {
    let api = baseline();
    let line = api
        .lines()
        .find(|line| line.starts_with("openapp::CurrencyCode::new: "))
        .expect("`openapp::CurrencyCode::new` is on the umbrella");
    assert!(
        line.contains("result::Result<Self, openapp::I18nError>"),
        "`CurrencyCode::new` must return a Result app code can spell: {line}"
    );
    let aliased: Vec<&str> = api
        .lines()
        .filter(|line| line.contains("openapp_i18n::error::Result"))
        .collect();
    assert!(
        aliased.is_empty(),
        "the baseline names the crate-path Result alias: {aliased:?}"
    );
}

#[test]
fn plural_category_names_no_icu_type() {
    let api = baseline();
    let foreign: Vec<&str> = api
        .lines()
        .filter(|line| line.contains("icu_plurals::"))
        .collect();
    assert!(
        foreign.is_empty(),
        "the umbrella surface names an ICU4X type: {foreign:?}"
    );
}
