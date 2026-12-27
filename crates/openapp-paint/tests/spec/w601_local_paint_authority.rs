//! Architecture RED: local callbacks need typed materials and a complete
//! authorized draw adapter; Color-only geometry cannot transport gradients.
use std::{fs, path::PathBuf};
fn source(name: &str) -> String {
    fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join(name),
    )
    .unwrap_or_default()
}
// Narrow declaration scanner: ignores comment lines and whitespace; controls
// below ensure docs and ordinary default-space declarations cannot satisfy it.
fn declaration(source: &str, kind: &str, name: &str) -> bool {
    openapp_test_source::walk::lex(source)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .any(|line| {
            line.split_whitespace()
                .collect::<String>()
                .starts_with(&format!("pub{kind}{name}<S="))
        })
}
#[test]
fn local_material_and_path_have_actual_space_parameter() {
    for (file, kind, name) in [
        ("paint.rs", "enum", "Paint"),
        ("paint.rs", "struct", "LinearGradient"),
        ("paint.rs", "struct", "RadialGradient"),
        ("path.rs", "struct", "Path"),
        ("path.rs", "struct", "PathBuilder"),
        ("path.rs", "enum", "PathSegment"),
    ] {
        assert!(
            declaration(&source(file), kind, name),
            "{name} must carry its actual drawing space"
        );
    }
}
#[test]
fn authorized_local_scope_has_complete_material_and_cache_operations() {
    let text = source("local_paint.rs");
    assert!(
        !text.contains("pub fn glass_rrect("),
        "backdrops are composition styles, not local draw primitives"
    );
    for method in [
        "fill_path",
        "stroke_path",
        "draw_shadow",
        "draw_paragraph_cached",
        "draw_image_cached",
        "fill_rect_effect",
    ] {
        assert!(
            text.lines()
                .any(|line| line.trim_start().starts_with(&format!("pub fn {method}("))),
            "missing local operation {method}"
        );
    }
}
#[test]
fn declaration_scanner_rejects_documentation_and_untyped_control() {
    assert!(!declaration(
        "/// pub struct Path<S = Committed> {}",
        "struct",
        "Path"
    ));
    assert!(!declaration("pub struct Path {}", "struct", "Path"));
    assert!(declaration(
        "pub struct Path<S = Committed> {}",
        "struct",
        "Path"
    ));
}

// Paragraph is an explicit low-level backend extension; a closed callback may
// submit immutable recorded data, but may not activate that extension itself.
fn restricted_paragraph_signature(source: &str) -> bool {
    openapp_test_source::walk::lex(source)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .any(|line| line.contains("pub fn draw_paragraph(") && line.contains("&RecordedParagraph"))
}
#[test]
fn restricted_paragraph_entry_accepts_only_owned_recorded_data() {
    assert!(restricted_paragraph_signature(&source("local_paint.rs")));
    let native = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src/native_overlay.rs"),
    )
    .unwrap();
    assert!(restricted_paragraph_signature(&native));
    let resource = source("recorded_paragraph.rs");
    assert!(resource.contains("struct RecordedParagraph"));
    assert!(
        !resource.contains("Arc<dyn Paragraph>")
            && !resource.contains("Box<dyn Paragraph>")
            && !resource.contains("&'a dyn Paragraph"),
        "recording must not retain the backend extension"
    );
}
#[test]
fn restricted_paragraph_signature_scanner_rejects_old_callback_and_comment() {
    assert!(!restricted_paragraph_signature(
        "pub fn draw_paragraph(&mut self, paragraph: &dyn Paragraph) {}"
    ));
    assert!(!restricted_paragraph_signature(
        "/// pub fn draw_paragraph(&mut self, paragraph: &RecordedParagraph) {}"
    ));
    assert!(restricted_paragraph_signature(
        "pub fn draw_paragraph(&mut self, paragraph: &RecordedParagraph) {}"
    ));
}
