//! The framework settings table says which settings a shipped app honours.
//!
//! `openapp_env::SETTINGS` lists every environment setting the framework
//! reads. A setting whose every reader in framework source is compiled only
//! with test support (`cfg(test)` or the `__test-support` feature) does
//! nothing in a shipped app; its row must say so by starting its meaning with
//! "Test-support", the way the font-hinting row does. Otherwise the
//! table presents a test switch as a live knob.
//!
//! The readers are found by the setting's quoted name in code (comments do not
//! count: the sources are read through the lexer with comments blanked) under
//! `crates/*/src`; a reader is gated when an enclosing item (or the file)
//! carries a test-support `cfg`. Settings with no reader in
//! framework source (read only by test targets) are out of scope for that arm.
//!
//! A second arm holds the table to "reads": every row's name appears, quoted,
//! in code somewhere in the repository's own Rust (framework, examples, tests,
//! xtask). A row nothing reads documents a knob that does nothing.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn framework_sources() -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    for krate in std::fs::read_dir(root().join("crates"))
        .expect("crates/")
        .flatten()
    {
        rust_files(&krate.path().join("src"), &mut files);
    }
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let text = xtask::walk::read_source(&path)
                .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
                .without_comments()
                .to_string();
            (path, text)
        })
        .collect()
}

/// `(name, meaning)` for every SETTINGS row.
fn settings_rows(env_lib: &str) -> Vec<(String, String)> {
    let field = |line: &str, key: &str| -> Option<String> {
        let start = line.find(key)? + key.len();
        let end = line[start..].find('"')? + start;
        Some(line[start..end].to_string())
    };
    env_lib
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("Setting {"))
        .map(|line| {
            (
                field(line, "name: \"").expect("row name"),
                field(line, "meaning: \"").expect("row meaning"),
            )
        })
        .collect()
}

fn is_test_gate(attr: &str) -> bool {
    let attr: String = attr.split_whitespace().collect();
    attr == "#[cfg(test)]"
        || attr == "#[cfg(feature=\"__test-support\")]"
        || attr == "#[cfg(any(test,feature=\"__test-support\"))]"
        || attr == "#[cfg(any(feature=\"__test-support\",test))]"
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Whether the attribute lines directly above `lines[header]` hold a test gate
/// (a doc line above the item is blank in the comment-free view).
fn header_gated(lines: &[&str], header: usize) -> bool {
    for line in lines[..header].iter().rev() {
        let line = line.trim();
        if line.starts_with("#[") {
            if is_test_gate(line) {
                return true;
            }
        } else if !line.is_empty() {
            return false;
        }
    }
    false
}

/// Whether the code at `lines[at]` is compiled only with test support: the
/// file carries an inner test gate, or an enclosing item (each header found by
/// strictly decreasing indentation in rustfmt-formatted source) is gated.
fn reader_gated(text: &str, lines: &[&str], at: usize) -> bool {
    if text
        .lines()
        .take_while(|l| l.trim().is_empty() || l.trim_start().starts_with("#!"))
        .any(|l| {
            l.trim_start().starts_with("#![cfg(") && is_test_gate(&l.trim().replace("#!", "#"))
        })
    {
        return true;
    }
    let mut level = indent(lines[at]);
    let mut i = at;
    while level > 0 && i > 0 {
        i -= 1;
        let line = lines[i];
        if line.trim().is_empty() || indent(line) >= level {
            continue;
        }
        if line.trim().starts_with('#') {
            continue;
        }
        level = indent(line);
        if header_gated(lines, i) {
            return true;
        }
    }
    false
}

#[test]
fn settings_read_only_under_test_support_say_so() {
    let env_lib = std::fs::read_to_string(root().join("crates/openapp-env/src/lib.rs"))
        .expect("read openapp-env");
    let rows = settings_rows(&env_lib);
    assert!(
        rows.len() > 20,
        "premise: the SETTINGS table parsed ({} rows)",
        rows.len()
    );
    let sources = framework_sources();

    let mut wrong = Vec::new();
    for (name, meaning) in &rows {
        let quoted = format!("\"{name}\"");
        let mut readers = 0usize;
        let mut gated = 0usize;
        for (_path, text) in &sources {
            let lines: Vec<&str> = text.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if !line.contains(&quoted) || line.trim_start().starts_with("Setting {") {
                    continue;
                }
                readers += 1;
                if reader_gated(text, &lines, i) {
                    gated += 1;
                }
            }
        }
        if readers > 0 && readers == gated && !meaning.starts_with("Test-support") {
            wrong.push(format!("{name}: {meaning:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "settings read only under test support, listed as shipping knobs (their meaning \
         must start with \"Test-support\"): {wrong:#?}"
    );
}

/// Every Rust source of the repository itself (not vendored or generated
/// trees), comments blanked.
fn repository_sources() -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    for dir in ["crates", "examples", "tests", "xtask", "benches"] {
        rust_files(&root().join(dir), &mut files);
    }
    files.sort();
    files
        .into_iter()
        .filter(|path| !path.components().any(|part| part.as_os_str() == "target"))
        .map(|path| {
            let text = xtask::walk::read_source(&path)
                .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
                .without_comments()
                .to_string();
            (path, text)
        })
        .collect()
}

#[test]
fn every_setting_has_a_reader() {
    let env_lib = std::fs::read_to_string(root().join("crates/openapp-env/src/lib.rs"))
        .expect("read openapp-env");
    let rows = settings_rows(&env_lib);
    assert!(
        rows.len() > 20,
        "premise: the SETTINGS table parsed ({} rows)",
        rows.len()
    );
    let sources = repository_sources();
    assert!(
        sources.len() > 500,
        "premise: the repository's Rust sources were read ({} files)",
        sources.len()
    );

    let unread: Vec<&str> = rows
        .iter()
        .map(|(name, _)| name.as_str())
        .filter(|name| {
            let quoted = format!("\"{name}\"");
            !sources.iter().any(|(_, text)| {
                text.lines().any(|line| {
                    line.contains(&quoted) && !line.trim_start().starts_with("Setting {")
                })
            })
        })
        .collect();
    assert!(
        unread.is_empty(),
        "SETTINGS rows that no code reads (remove the row, or restore its reader): {unread:#?}"
    );
}
