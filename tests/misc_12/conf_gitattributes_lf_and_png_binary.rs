//! Windows-port Wave 0 (dev-02): the repository must normalise line endings
//! itself. Fluent catalogs, `include_str!` witnesses, line-comparing
//! source-presence tests and `scripts/known_red_tests.txt` are byte-sensitive,
//! and a Windows checkout with `core.autocrlf=true` would rewrite them. A
//! committed `.gitattributes` makes the checkout byte-stable on every OS; this
//! test pins the two lines that matter and that binaries stay untouched.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 0, dev-02).

use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn gitattributes_normalises_text_to_lf_and_marks_png_binary() {
    let text = std::fs::read_to_string(root().join(".gitattributes"))
        .expect(".gitattributes must exist at the workspace root (dev-02)");
    let rules: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    assert!(
        rules.contains(&"* text=auto eol=lf"),
        "missing the catch-all LF rule; rules: {rules:?}"
    );
    assert!(
        rules.contains(&"*.png binary"),
        "goldens must be marked binary; rules: {rules:?}"
    );
    assert!(
        rules.contains(&"*.ftl text eol=lf"),
        "Fluent catalogs must be LF; rules: {rules:?}"
    );
}

/// The tracked text files must already BE LF, otherwise the rule above would
/// renormalise them on the next commit and every byte-comparing witness would
/// move. Reads a handful of the byte-sensitive inputs directly.
#[test]
fn byte_sensitive_inputs_are_lf_in_the_tree() {
    for rel in [
        "scripts/known_red_tests.txt",
        "scripts/known_red_gate.py",
        "crates/openapp-widgets/i18n/en-US/widgets.ftl",
        ".gitattributes",
    ] {
        let p = root().join(rel);
        if !p.is_file() {
            continue; // catalog paths may move; the registry + script are the load-bearing ones
        }
        let bytes = std::fs::read(&p).unwrap();
        assert!(!bytes.contains(&b'\r'), "{rel} contains a CR byte");
    }
}
