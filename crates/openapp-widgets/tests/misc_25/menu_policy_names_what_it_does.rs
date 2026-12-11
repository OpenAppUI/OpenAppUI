//! `MenuPolicy` names the two menu-bar presentations the framework has: the
//! framework's DRAWN bar (the default) and the platform's NATIVE bar
//! (`MenuBarPresentation::Native`). The old names said the opposite: the
//! default `PlatformNative` was the drawn bar, and `AppGlobal` installed a
//! per-window bar on Windows; `PerWindow` was refused everywhere.
//!
//! `MenuPolicy` is framework-internal (apps choose through
//! `MenuBarPresentation`), so the variants are read from its definition.

#[test]
fn the_menu_policy_variants_are_drawn_and_native() {
    // The code view (comments and literals blanked) through the one lexer, so
    // only the variant lines are left in the enum body.
    let lexed = xtask::walk::lex(include_str!("../../../openapp-platform/src/error.rs"))
        .expect("source-presence input must lex");
    let source = lexed.code();
    let body = &source[source.find("pub enum MenuPolicy {").expect("MenuPolicy")..];
    let body = &body[..body.find('}').expect("enum end")];
    let variants: Vec<&str> = body
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("#["))
        .map(|l| l.trim_end_matches(','))
        .collect();
    assert_eq!(variants, ["Drawn", "Native"], "MenuPolicy variants");
}
