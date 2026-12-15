//! The docs of every crate the umbrella re-exports describe what the code does
//! now, not which release planned it: no doc comment carries a `v0.N` label.
//!
//! The scope is the umbrella itself plus every workspace crate among its
//! normal dependencies (read from `crates/openapp/Cargo.toml`, every target
//! table), because their items render through `openapp::`. Each crate's
//! `src/` is read through the one source lexer, and only doc comments count
//! (`///`, `//!`, `/** */`, `/*! */`), so a string literal or a plain comment
//! never does.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use toml::{Table, Value};
use xtask::walk::CommentKind;

/// The workspace crates whose items render through the umbrella: the umbrella
/// and its normal `openapp-*` dependencies.
fn rendered_crates(root: &Path) -> BTreeSet<String> {
    let manifest = root.join("crates/openapp/Cargo.toml");
    let text = std::fs::read_to_string(&manifest)
        .unwrap_or_else(|error| panic!("{}: {error}", manifest.display()));
    let table: Table = text
        .parse()
        .unwrap_or_else(|error| panic!("{}: {error}", manifest.display()));
    let mut tables: Vec<&Table> = Vec::new();
    if let Some(Value::Table(deps)) = table.get("dependencies") {
        tables.push(deps);
    }
    if let Some(Value::Table(targets)) = table.get("target") {
        for target in targets.values() {
            if let Some(Value::Table(deps)) = target.get("dependencies") {
                tables.push(deps);
            }
        }
    }
    let mut crates: BTreeSet<String> = tables
        .iter()
        .flat_map(|deps| deps.keys())
        .filter(|name| {
            name.starts_with("openapp-") && root.join("crates").join(name.as_str()).is_dir()
        })
        .cloned()
        .collect();
    crates.insert("openapp".to_owned());
    for expected in [
        "openapp-widgets",
        "openapp-widget",
        "openapp-text",
        "openapp-paint",
        "openapp-platform",
    ] {
        assert!(
            crates.contains(expected),
            "the umbrella's dependency read lost `{expected}`: {crates:?}"
        );
    }
    crates
}

/// A `v0.N` release label at a word boundary.
fn release_labels(text: &str) -> bool {
    text.match_indices("v0.").any(|(at, _)| {
        let boundary = text[..at]
            .chars()
            .last()
            .is_none_or(|c| !c.is_alphanumeric());
        boundary && text[at + 3..].starts_with(|c: char| c.is_ascii_digit())
    })
}

#[test]
fn umbrella_crate_docs_carry_no_release_roadmap() {
    let root = xtask::walk::resolve_workspace_root();
    let mut findings = Vec::new();
    let mut files_read = 0usize;
    for name in rendered_crates(&root) {
        let src = root.join("crates").join(&name).join("src");
        let mut files: Vec<PathBuf> = Vec::new();
        xtask::walk::collect_rs_files(&src, &mut files)
            .unwrap_or_else(|error| panic!("{}: {error}", src.display()));
        files.sort();
        for file in files {
            files_read += 1;
            let lexed = xtask::walk::read_source(&file)
                .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            let rel = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .display()
                .to_string();
            for comment in lexed
                .comments()
                .filter(|comment| comment.kind != CommentKind::Plain)
            {
                for (offset, line) in comment.text.lines().enumerate() {
                    if release_labels(line) {
                        findings.push(format!("{rel}:{}: {}", comment.line + offset, line.trim()));
                    }
                }
            }
        }
    }
    assert!(
        files_read > 500,
        "the walk read only {files_read} source files"
    );
    assert!(
        findings.is_empty(),
        "describe what the code does, not which release planned it ({} doc lines):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

/// The label rule itself: a release label counts, a version number inside a
/// word or a dependency version does not.
#[test]
fn the_release_label_rule() {
    assert!(release_labels("in v0.2 this grows a cache"));
    assert!(release_labels("(v0.1; see above)"));
    assert!(release_labels("v0.2+"));
    assert!(!release_labels("taffy v0 tracks"));
    assert!(!release_labels("dev0.1"));
    assert!(!release_labels("the 0.2 release of a dependency"));
}
