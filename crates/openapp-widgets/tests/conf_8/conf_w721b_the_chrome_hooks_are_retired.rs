//! **The document chrome has ONE door: the hooks are retired** (card `w7-21b`,
//! stage b of the w7-21 INDEX, extended by U4-12 page-layer unification).
//!
//! Stage a (w7-21a) made app chrome over a RichDocArea ONE layer type
//! (`DocChromeLayer`, registered through `chrome_layer`) and kept the three
//! old hooks forwarding into the list: `block_overlay` / `block_underlay`
//! (boxed paint closures, `BlockOverlayPaintFn`) and `drag_policy` (a
//! `DocDragPolicy`). Stage b retires them — one door, one vocabulary.
//!
//! Source presence (AP#15), comments dropped:
//!
//! 1. The retired names exist in no production code (openapp-widgets/src, the
//!    `openapp` umbrella).
//! 2. Nothing in the repository's tests or examples calls a retired builder or
//!    implements `DocDragPolicy`; the chrome they install is `chrome_layer(..)`.
//! 3. No `impl DocChromeLayer for` a closure or fn type, anywhere (owner ruling
//!    A6-15 #1: a layer is a NAMED type) — a standing guard: green before and
//!    after (stage a added none); the AP#18 run pins it.
//!
//! RED before the card (sniff 813ccde8ad): every retired name live in
//! rich_doc_area.rs and both crate roots; 7 test files on the hooks.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::rda_source;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every `.rs` file under `dir` (recursively), sorted; `target` skipped.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "target") {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// `(line, code)` with `//` comments dropped.
fn code(text: &str) -> Vec<(usize, String)> {
    xtask::walk::lex(text)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.to_owned()))
        .collect()
}

fn rel(p: &Path) -> String {
    p.strip_prefix(repo()).unwrap_or(p).display().to_string()
}

fn has_word(line: &str, word: &str) -> bool {
    line.split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|w| w == word)
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source presence over openapp-widgets/src rich_doc_area.rs + lib.rs and openapp/src/lib.rs code (comments dropped): no `fn block_overlay(` / `fn block_underlay(` / `fn drag_policy(` / `BlockOverlayPaintFn` / `DocDragPolicy` / `ChromeEntry::Hook` / `ChromeEntry::Policy`
#[test]
fn the_retired_names_are_gone() {
    let mut findings = Vec::new();
    let rda_path = repo().join("crates/openapp-widgets/src/rich_doc_area.rs");
    let rda = rda_source::read_to_string(&rda_path).expect("rich_doc_area.rs");
    for (n, l) in code(&rda) {
        for needle in [
            "fn page_workspace(",
            "fn page_card(",
            "fn page_overlay(",
            "fn block_overlay(",
            "fn block_underlay(",
            "fn drag_policy(",
            "ChromeEntry::Hook",
            "ChromeEntry::Policy",
            "Hook {",
            "Policy(Rc",
        ] {
            if l.contains(needle) {
                findings.push(format!(
                    "crates/openapp-widgets/src/rich_doc_area.rs:{n}: `{needle}` is live"
                ));
            }
        }
        for word in [
            "WorkspacePaintFn",
            "PageChromePaintFn",
            "BlockOverlayPaintFn",
            "DocDragPolicy",
        ] {
            if has_word(&l, word) {
                findings.push(format!(
                    "crates/openapp-widgets/src/rich_doc_area.rs:{n}: `{word}` is live"
                ));
            }
        }
    }
    for root in [
        "crates/openapp-widgets/src/lib.rs",
        "crates/openapp/src/lib.rs",
    ] {
        let text = rda_source::read_to_string(repo().join(root)).expect("a crate root");
        for (n, l) in code(&text) {
            if has_word(&l, "DocDragPolicy") {
                findings.push(format!("{root}:{n}: re-exports `DocDragPolicy`"));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w7-21b] the retired chrome hooks: {} findings\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source census over every crates/*/tests and examples .rs file (code only): no `.block_overlay(` / `.block_underlay(` / `.drag_policy(` call and no `DocDragPolicy for` impl — chrome is installed through chrome_layer
#[test]
fn no_test_or_example_installs_chrome_through_a_retired_hook() {
    let mut findings = Vec::new();
    let mut files = Vec::new();
    for crate_dir in std::fs::read_dir(repo().join("crates"))
        .expect("crates")
        .flatten()
    {
        files.extend(rust_files(&crate_dir.path().join("tests")));
    }
    files.extend(rust_files(&repo().join("examples")));
    let me = file!().rsplit(['/', '\\']).next().unwrap_or("");
    for f in files {
        if f.file_name().is_some_and(|n| n == me) {
            continue;
        }
        let Ok(text) = rda_source::read_to_string(&f) else {
            continue;
        };
        for (n, l) in code(&text) {
            for needle in [
                ".page_workspace(",
                ".page_card(",
                ".page_overlay(",
                ".block_overlay(",
                ".block_underlay(",
                ".drag_policy(",
                "DocDragPolicy for",
            ] {
                if l.contains(needle) {
                    findings.push(format!("{}:{n}: `{needle}`", rel(&f)));
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w7-21b] {} sites install chrome through a retired hook:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source census over every crates/*/src, crates/*/tests and examples .rs file (code only): no `impl ... DocChromeLayer for` whose implementing type is a closure / fn type (a generic over `Fn`, `fn(`, `dyn Fn`) — owner ruling A6-15 #1
#[test]
fn no_closure_is_a_chrome_layer() {
    let mut findings = Vec::new();
    let mut files = Vec::new();
    for crate_dir in std::fs::read_dir(repo().join("crates"))
        .expect("crates")
        .flatten()
    {
        files.extend(rust_files(&crate_dir.path().join("src")));
        files.extend(rust_files(&crate_dir.path().join("tests")));
    }
    files.extend(rust_files(&repo().join("examples")));
    for f in files {
        let Ok(text) = rda_source::read_to_string(&f) else {
            continue;
        };
        for (n, l) in code(&text) {
            // An impl line (a census's string literal naming the shape is not one).
            if !l.trim_start().starts_with("impl") {
                continue;
            }
            if let Some((head, ty)) = l.split_once("DocChromeLayer for") {
                let closure = ty.contains("Fn")
                    || ty.contains("fn(")
                    || (head.contains("impl<") && head.contains("Fn"));
                if closure {
                    findings.push(format!("{}:{n}: {}", rel(&f), l.trim()));
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w7-21b] {} closure chrome layers:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=CONTROL — the readers drop comments, match whole words, and see a closure impl
#[test]
fn the_census_reads_code_words_and_closure_impls() {
    assert_eq!(code("x // DocDragPolicy")[0].1.trim(), "x");
    assert!(has_word("use a::{DocDragPolicy, B};", "DocDragPolicy"));
    assert!(!has_word("DocDragPolicyX", "DocDragPolicy"));
    for alias in ["WorkspacePaintFn", "PageChromePaintFn"] {
        assert!(has_word(&format!("type {alias} = Box<dyn Fn()>;"), alias));
        assert!(!has_word(&format!("{alias}X"), alias));
    }
    for builder in ["page_workspace", "page_card", "page_overlay"] {
        assert!(code(&format!("area.{builder}(|_,_| {{}});"))[0]
            .1
            .contains(&format!(".{builder}(")));
        assert!(!code(&format!("// area.{builder}(|_,_| {{}});"))[0]
            .1
            .contains(&format!(".{builder}(")));
    }
    let (head, ty) = "impl<F: Fn()> DocChromeLayer for F {"
        .split_once("DocChromeLayer for")
        .unwrap();
    assert!(head.contains("impl<") && head.contains("Fn") && !ty.contains("Fn"));
}
