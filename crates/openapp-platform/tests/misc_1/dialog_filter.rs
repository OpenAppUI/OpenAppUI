//! Integration test for the `FileDialog` filter / title / default-name
//! serialization path. Uses the `MockFileDialogBackend` (gated behind the
//! `__test-mock-os` cargo feature) so the test never spawns a real
//! `NSOpenPanel`.
//!
//! Run via:
//!
//! ```bash
//! cargo test -p openapp-platform --features __test-mock-os
//! ```
//!
//! Without the feature, the test compiles to a no-op shim (the
//! `__test_only` module path is `cfg`-gated).

use openapp_platform::dialog::__test_only::{with_mock_backend_captures, DialogKind};
use openapp_platform::FileDialog;

#[test]
fn open_dialog_filter_serializes_correctly_via_public_api() {
    // Round-trip every builder field through the FileDialog public API
    // and assert the mock backend received the configuration intact.
    let captures = with_mock_backend_captures(|| {
        let _ = FileDialog::new()
            .title("Pick a source file")
            .add_filter("Text", &["txt", "md"])
            .add_filter("Source", &["rs"])
            .default_name("file.txt")
            .open_file();
    });
    assert_eq!(captures.len(), 1);
    let captured = &captures[0];
    assert_eq!(captured.title.as_deref(), Some("Pick a source file"));
    assert_eq!(captured.default_name.as_deref(), Some("file.txt"));
    assert_eq!(captured.filters.len(), 2);
    assert_eq!(captured.filters[0].name, "Text");
    assert_eq!(
        captured.filters[0].extensions,
        vec!["txt".to_string(), "md".to_string()]
    );
    assert_eq!(captured.filters[1].name, "Source");
    assert_eq!(captured.filters[1].extensions, vec!["rs".to_string()]);
    for f in &captured.filters {
        for ext in &f.extensions {
            assert!(
                !ext.starts_with('.'),
                "extensions must NOT carry a leading dot; got {ext:?}"
            );
        }
    }
    assert_eq!(captured.kind, DialogKind::Open);

    // save_file path: kind=Save, default_name preserved.
    let captures2 = with_mock_backend_captures(|| {
        let _ = FileDialog::new().default_name("untitled.txt").save_file();
    });
    assert_eq!(captures2.len(), 1);
    assert_eq!(captures2[0].kind, DialogKind::Save);
    assert_eq!(captures2[0].default_name.as_deref(), Some("untitled.txt"));
}

/// Rank 15c (TEST-ONLY). Contract pinned: `FileDialog::add_filter` stores the
/// supplied extensions VERBATIM — no leading-dot stripping, no case folding,
/// no empty-string filtering (dialog.rs:79-91 rustdoc says "stored verbatim").
/// The public API contract is bare lowercase extensions (`"txt"`, NOT
/// `".txt"`), but the builder does NOT enforce or normalize that — it is a
/// plain `to_owned()` of whatever the caller passes. This pins the actual
/// round-trip so a future normalization change is visible: feeding `".TXT"`
/// (leading dot + uppercase) and `""` (empty) must round-trip BYTE-IDENTICAL
/// through the mock-captured `FileFilter::extensions`.
// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=mechanism-witness; mechanism=dialog-filter-verbatim-store
#[test]
fn add_filter_stores_extensions_verbatim() {
    // Leading-dot + uppercase ("./TXT"-style) and a stray empty extension —
    // none of which the v0.1 builder normalizes away.
    let captures = with_mock_backend_captures(|| {
        let _ = FileDialog::new()
            .add_filter("Verbatim", &[".TXT", "Md", "", "rS"])
            .open_file();
    });

    assert_eq!(captures.len(), 1, "expected one captured invocation");
    let captured = &captures[0];
    assert_eq!(captured.filters.len(), 1);
    assert_eq!(captured.filters[0].name, "Verbatim");

    // The list survives byte-for-byte, in declaration order: the leading dot
    // on ".TXT" is preserved, the mixed/upper case of "Md"/"rS" is preserved,
    // and the empty "" extension is NOT dropped. v0.1 does ZERO normalization.
    assert_eq!(
        captured.filters[0].extensions,
        vec![
            ".TXT".to_string(),
            "Md".to_string(),
            String::new(),
            "rS".to_string(),
        ],
        "add_filter stores extensions verbatim — no dot-strip, no case-fold, \
         no empty filtering (dialog.rs:79-91)"
    );
}
