//! The unreleased composition surface has one entry point, not compatibility aliases.

#[test]
fn unified_dynamic_is_the_only_constructor() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../openapp-widget/src/reactive.rs"
    ))
    .unwrap();
    let lexed = xtask::walk::lex(&source).unwrap();
    let code = lexed.without_comments();
    assert_eq!(code.matches("pub fn dynamic<").count(), 1);
    for removed in ["dynamic_from", "dynamic_with", "dynamic_from_with"] {
        assert!(
            !code.contains(&format!("pub fn {removed}<")),
            "legacy constructor {removed} returned"
        );
    }
}
