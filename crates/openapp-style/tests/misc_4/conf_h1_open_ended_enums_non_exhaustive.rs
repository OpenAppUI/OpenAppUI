//! Open-ended public style enums are `#[non_exhaustive]`, so a later style
//! target or theme diagnostic is not a breaking change to every app `match`.

/// The attribute lines above `item`, read in the code view (comments and
/// literals blanked at their offsets), so rustdoc lines read as blank.
fn attrs_before(source: &str, item: &str) -> Vec<String> {
    let lexed = openapp_test_source::walk::lex(source).expect("source-presence input must lex");
    let code = lexed.code();
    let at = code
        .find(item)
        .unwrap_or_else(|| panic!("{item} not found"));
    code[..at]
        .lines()
        .rev()
        .map(str::trim)
        .take_while(|l| l.is_empty() || l.starts_with("#["))
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

#[test]
fn style_target_and_theme_diagnostic_are_non_exhaustive() {
    for (file, source, item) in [
        (
            "style_slots.rs",
            include_str!("../../src/style_slots.rs"),
            "pub enum StyleTarget",
        ),
        (
            "theme_spec.rs",
            include_str!("../../src/theme_spec.rs"),
            "pub enum ThemeDiagnostic",
        ),
    ] {
        assert!(
            attrs_before(source, item)
                .iter()
                .any(|attr| attr == "#[non_exhaustive]"),
            "{file}: `{item}` is exhaustive: adding a variant breaks every app match"
        );
    }
}
