//! Card `w5-196` (RED-first) — no test builds a path into the tracked
//! style-axes report directory.
//!
//! A test's run-time evidence (frames, sheets, JSON) is written under the
//! build target — `<workspace>/target/style-axes-evidence/<card>/…`, beside
//! the headless harness's `<workspace>/target/headless-failures/` — never
//! into a tracked path. The tree stays clean after any run, `git add -u` is
//! safe, and no run silently rewrites a delivered report. Delivered evidence
//! is copied into the report directory by the card's author, once, by hand.
//!
//! The scan: every `.rs` file under `crates/*/tests`, `examples/*/tests` and
//! the workspace `tests/`, comment lines skipped, for a path into the report
//! directory, spelled as one literal or as joined components (a line naming
//! both the `"style-axes"` and the `"reports"` component).
//!
//! RED by file:line until w5-196 lands (eight sites in seven files on sniff
//! 278d0afcc0: six batch-6 writers in openapp-widgets behav_47 / conf_5 and
//! the DevTools input-workspace frames in openapp-devtools misc); green with
//! no allow-list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

/// The tracked report directory, assembled so this file never carries it as
/// one literal (the scan reads this file too).
fn reports_dir() -> String {
    [
        "docs",
        "build",
        concat!("style", "-axes"),
        concat!("rep", "orts"),
    ]
    .join("/")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every non-comment line of `text` that builds a path into the report
/// directory, as `label:line`.
fn report_writes(label: &str, text: &str) -> Vec<String> {
    let literal = reports_dir();
    xtask::walk::lex(text)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .enumerate()
        .filter(|(_, line)| {
            line.contains(&literal)
                || (line.contains("\"style-axes\"") && line.contains("\"reports\""))
        })
        .map(|(n, _)| format!("{label}:{}", n + 1))
        .collect()
}

/// `crates/*/tests`, `examples/*/tests` and the workspace `tests/`.
fn test_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![root.join("tests")];
    for parent in ["crates", "examples"] {
        let Ok(entries) = std::fs::read_dir(root.join(parent)) else {
            continue;
        };
        for entry in entries {
            let tests = entry.expect("dir entry").path().join("tests");
            if tests.is_dir() {
                dirs.push(tests);
            }
        }
    }
    dirs.sort();
    dirs
}

#[test]
fn no_test_writes_evidence_into_the_tracked_reports() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for dir in test_dirs(root) {
        rust_files(&dir, &mut files);
    }
    files.sort();
    assert!(
        files.len() > 1000,
        "the workspace test trees are readable ({} files)",
        files.len()
    );
    let mut found = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).expect("readable test source");
        let label = file
            .strip_prefix(root)
            .unwrap_or(file)
            .display()
            .to_string();
        found.extend(report_writes(&label, &text));
    }
    assert!(
        found.is_empty(),
        "{} test line(s) build a path into the tracked `{}` — run-time evidence goes under \
         `<workspace>/target/style-axes-evidence/<card>/` and is copied into the report by hand \
         at delivery (w5-196):\n  {}",
        found.len(),
        reports_dir(),
        found.join("\n  ")
    );
}

/// The scanner's own rules: the literal, the joined components, a comment
/// skipped, and the evidence root under `target/` not matched.
#[test]
fn the_scanner_catches_report_paths_and_nothing_else() {
    let literal = reports_dir();
    let text = [
        format!("let root = manifest.join(\"../../{literal}/codex-batch6/w6-03b/frames\");"),
        "let root = root.join(\"docs\").join(\"build\").join(\"style-axes\").join(\"reports\");".to_owned(),
        format!("// evidence was delivered to {literal}/w3-24-density/"),
        "let root = manifest.join(\"../../target/style-axes-evidence/codex-batch6/w6-03b/frames\");".to_owned(),
        "let doc = root.join(\"docs\").join(\"WIDGETS.md\");".to_owned(),
    ]
    .join("\n");
    assert_eq!(report_writes("t.rs", &text), vec!["t.rs:1", "t.rs:2"]);
}
