//! `EffectHandle::run_pending` is a framework-internal service door, not app
//! surface: it is `#[doc(hidden)]`, so it leaves the public API listing, and
//! its rustdoc addresses no "framework owners".

#![forbid(unsafe_code)]

#[test]
fn run_pending_is_off_the_public_surface() {
    let lexed = openapp_test_source::walk::lex(include_str!("../../src/effect.rs"))
        .expect("source-presence input must lex");
    // The code view: comments and literals blanked at their offsets, so the
    // lines above the item are its attributes and blank lines.
    let code = lexed.code();
    let at = code
        .find("pub fn run_pending(")
        .expect("run_pending exists");
    let attrs: Vec<&str> = code[..at]
        .lines()
        .rev()
        .map(str::trim)
        .take_while(|l| l.is_empty() || l.starts_with("#["))
        .collect();
    let doc = lexed.doc_before(at);
    assert!(
        attrs.contains(&"#[doc(hidden)]"),
        "EffectHandle::run_pending must be #[doc(hidden)]"
    );
    assert!(
        !doc.iter()
            .any(|comment| comment.text.contains("Framework owners")),
        "the hidden door's doc does not address app readers"
    );
}
