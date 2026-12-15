//! **w6-04a2c — the caret face of ONE testkit `EditorProbe`.**
//!
//! The editors answered their caret facts to tests through per-editor doors:
//! `caret_for_test` (×5; RichDocArea's a `DocCaret`), `install_caret_for_test`
//! (×4), `__test_peek_paragraph` (×4), TextArea's `__test_caret` (a byte-twin
//! of its `caret_for_test`) and `__test_move_caret_down_with_layout`,
//! RichDocArea's `caret_local_rect_for_test` and RichTextArea's
//! `caret_height_for_test` — ~290 call sites over ~70 files.
//!
//! The rule (w6-06: one door per fact): ONE door, the testkit's
//! `EditorProbe::of(&editor)`, over the editors' one __test-support target
//! (`openapp_widgets::editor` `EditorProbeTarget`, src/editor/probe.rs),
//! which answers from the editor's ONE `edit_document()` — the same document
//! its mount hands the runtime. No retired door is declared or called
//! anywhere else in the workspace.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

const RETIRED: [&str; 7] = [
    "caret_for_test",
    "install_caret_for_test",
    "__test_peek_paragraph",
    "__test_caret",
    "__test_move_caret_down_with_layout",
    "caret_local_rect_for_test",
    "caret_height_for_test",
];

fn workspace() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name == "target" || name.starts_with('.') {
                continue;
            }
            rust_files(&path, out);
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// Every `name` in `code` (a line of the one lexer's comment-blanked view) used
/// as an identifier (not a longer one's part).
fn mentions(code: &str, name: &str) -> bool {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    code.match_indices(name).any(|(i, _)| {
        let before = code[..i].chars().next_back();
        let after = code[i + name.len()..].chars().next();
        !before.is_some_and(ident) && !after.is_some_and(ident)
    })
}

#[test]
fn no_retired_editor_caret_door_is_declared_or_called_outside_the_one_probe() {
    let root = workspace();
    let mut files = Vec::new();
    for top in ["crates", "examples"] {
        rust_files(&root.join(top), &mut files);
    }
    files.sort();
    let allowed = |rel: &str| {
        rel.starts_with("crates/openapp-widgets-testkit/")
            || rel == "crates/openapp-widgets/src/editor/probe.rs"
            || rel == "crates/openapp-widgets/tests/conf_2/conf_w604a2c_one_editor_probe.rs"
    };
    let mut findings = Vec::new();
    for path in &files {
        let rel = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if allowed(&rel) {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(path) else {
            continue;
        };
        let lexed = xtask::walk::lex(&src).expect("source-presence input must lex");
        for (n, line) in lexed.without_comments().lines().enumerate() {
            for name in RETIRED {
                if mentions(line, name) {
                    findings.push(format!(
                        "{rel}:{}: `{name}` — the editor caret door is `EditorProbe::of(&editor)`",
                        n + 1
                    ));
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "w6-04a2c — one EditorProbe door; {} retired-door line(s):\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}
