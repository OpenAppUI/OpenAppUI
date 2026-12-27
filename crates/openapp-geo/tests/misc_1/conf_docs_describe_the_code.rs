//! The crate's rustdoc describes the code as it is: window coordinates are
//! logical pixels, the space module does not deny the paint re-tag that
//! exists, and `Locale::from_bcp47` does not promise a semantic validation
//! that no locale switch performs.
//!
//! Source-presence over doc comments (`///`, `//!`) of `src/`.

use std::path::Path;

fn read(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel))
        .expect("source file is readable")
}

/// The outer doc block of the first item whose code contains `item`, read
/// through the one source lexer.
fn doc_above(source: &str, item: &str) -> String {
    let lexed = openapp_test_source::walk::lex(source).expect("source lexes");
    let code = lexed.code();
    let at = code
        .find(item)
        .unwrap_or_else(|| panic!("`{item}` is in its file"));
    let line_start = code[..at].rfind('\n').map_or(0, |n| n + 1);
    lexed
        .doc_before(line_start)
        .iter()
        .map(|c| c.text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every inner doc comment of the file, joined.
fn module_doc(source: &str) -> String {
    let lexed = openapp_test_source::walk::lex(source).expect("source lexes");
    lexed
        .comments()
        .filter(|c| c.kind == openapp_test_source::walk::CommentKind::InnerDoc)
        .map(|c| c.text.to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn window_space_is_documented_as_logical_pixels() {
    let doc = doc_above(&read("space.rs"), "pub enum Window {}");
    assert!(
        !doc.contains("Physical"),
        "space::Window says physical coordinates; window positions are logical pixels:\n{doc}"
    );
    assert!(
        doc.contains("logical"),
        "space::Window names its unit (logical pixels)"
    );
}

#[test]
fn space_module_does_not_deny_the_paint_retag() {
    let module = module_doc(&read("space.rs"));
    assert!(
        !module.contains("offers no cast or"),
        "the space module says no cast exists; Paint::in_space re-tags paint geometry"
    );
}

#[test]
fn from_bcp47_promises_no_semantic_validation_downstream() {
    let doc = doc_above(&read("locale.rs"), "pub fn from_bcp47(");
    assert!(
        !doc.contains("semantic") || !doc.contains("set_locale"),
        "from_bcp47 says set_locale validates semantically; set_locale accepts any Locale:\n{doc}"
    );
}
