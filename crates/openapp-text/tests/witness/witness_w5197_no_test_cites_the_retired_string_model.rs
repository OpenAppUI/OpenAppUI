//! Card `w5-197` (RED-first) — no openapp-text test cites the retired
//! String model's source file.
//!
//! w5-90 deleted `impl TextModel for String` together with its source file;
//! the plain model is `GapBuffer`, which owns its composition range and
//! version. A comment that names a file:line is a pointer and rots like one
//! (w7-13's reason): every citation of the deleted file points at nothing,
//! and several of them justified assertions loosened for the address-keyed
//! sidecar, which no longer exists.
//!
//! The scan: every `.rs` file under `crates/openapp-text/tests`, comments
//! included (the citations live in comments), for the deleted file's name.
//!
//! RED by file:line until w5-197 lands (fourteen files on sniff
//! 278d0afcc0); green with no allow-list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

/// The deleted file's name, assembled so this file never carries it as one
/// literal (the scan reads this file too).
fn retired_file() -> String {
    [concat!("string", "_model"), "rs"].join(".")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable test dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every line of `text` naming the retired file, as `label:line`.
fn citations(label: &str, text: &str) -> Vec<String> {
    let needle = retired_file();
    text.lines()
        .enumerate()
        .filter(|(_, line)| line.contains(&needle))
        .map(|(n, _)| format!("{label}:{}", n + 1))
        .collect()
}

#[test]
fn no_text_test_cites_the_retired_string_model() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut files = Vec::new();
    rust_files(&tests, &mut files);
    files.sort();
    assert!(
        files.len() > 100,
        "the openapp-text test tree is readable ({} files)",
        files.len()
    );
    let mut found = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).expect("readable test source");
        let label = file
            .strip_prefix(&tests)
            .unwrap_or(file)
            .display()
            .to_string();
        found.extend(citations(&label, &text));
    }
    assert!(
        found.is_empty(),
        "{} line(s) in openapp-text/tests cite `{}`, deleted by w5-90 — re-point the comment to \
         the GapBuffer site or delete it, and pin any assertion it loosened (w5-197):\n  {}",
        found.len(),
        retired_file(),
        found.join("\n  ")
    );
}

/// The scanner's own rules: a comment citation and a code mention are both
/// findings; a test name that merely contains the stem is not.
#[test]
fn the_scanner_catches_the_file_name_and_nothing_else() {
    let file = retired_file();
    let text = [
        format!("// the guard at {file}:134"),
        format!("let p = \"src/{file}\";"),
        "fn string_model_stale_composition_range_clamps() {}".to_owned(),
        "// gap_buffer.rs `replace` clamps".to_owned(),
    ]
    .join("\n");
    assert_eq!(citations("t.rs", &text), vec!["t.rs:1", "t.rs:2"]);
}
