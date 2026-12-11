//! **A tooltip has ONE door: `MountCtx::tooltip`** (card `w5-31`, unification
//! hunt 3 U3-31).
//!
//! A tooltip was declared four ways:
//! - the `Widget::tooltip_text` hook, read pre-ID by the arena;
//! - Avatar's builder, through that hook;
//! - two non-mountable `Tooltip` carrier structs, one in openapp-widgets
//!   button.rs and one in openapp-widget popup.rs. Their `delay` reached
//!   nothing.
//!
//! The show path reads one thing, the node's tooltip capability, so the one
//! door is the mount-time declaration that writes it. `Button::tooltip` /
//! `Avatar::tooltip` stay as builders and declare through it.
//!
//! Source presence (AP#15), comments dropped:
//!
//! 1. The hook and both carrier structs are gone. No crate root
//!    re-exports a `Tooltip`, and the arena reads no widget hook for one.
//! 2. No widget anywhere (src, tests, examples) implements the hook, and
//!    nothing constructs a carrier.
//! 3. `MountCtx::tooltip` exists, and Button and Avatar declare through it.
//!
//! The behavioural witness (the door is live, reactive and widget-agnostic,
//! and the one dwell is the overlay's) is `behav_w531_one_tooltip_door`.
//!
//! RED before the card (sniff 876de5730a): the hook is live with 9 overrides,
//! both structs and their re-exports are live, and no door exists.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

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

fn read(rel_path: &str) -> String {
    std::fs::read_to_string(repo().join(rel_path)).unwrap_or_else(|e| panic!("{rel_path}: {e}"))
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source presence (code only) over openapp-widget widget.rs / popup.rs / arena.rs / lib.rs, openapp-widgets button.rs / lib.rs and openapp lib.rs: no `fn tooltip_text(&self)` hook, no `pub struct Tooltip`, no widget-hook read in the arena, no `Tooltip` re-export
#[test]
fn the_tooltip_hook_and_both_carriers_are_gone() {
    let mut findings = Vec::new();
    let checks: [(&str, &str); 3] = [
        (
            "crates/openapp-widget/src/widget.rs",
            "fn tooltip_text(&self)",
        ),
        ("crates/openapp-widgets/src/button.rs", "pub struct Tooltip"),
        ("crates/openapp-widget/src/popup.rs", "pub struct Tooltip"),
    ];
    for (path, needle) in checks {
        let text = read(path);
        for (n, l) in code(&text) {
            if l.contains(needle) && !l.contains("pub struct TooltipOverlay") {
                findings.push(format!("{path}:{n}: `{needle}` is live"));
            }
        }
    }
    let arena = read("crates/openapp-widget/src/arena.rs");
    for (n, l) in code(&arena) {
        if l.contains(".as_ref().tooltip_text()") || l.contains(").tooltip_text()") {
            findings.push(format!(
                "crates/openapp-widget/src/arena.rs:{n}: the arena reads a widget's tooltip hook"
            ));
        }
    }
    for root in [
        "crates/openapp-widget/src/lib.rs",
        "crates/openapp-widgets/src/lib.rs",
        "crates/openapp/src/lib.rs",
    ] {
        // A crate root names `Tooltip` in code only to re-export it.
        for (n, l) in code(&read(root)) {
            if has_word(&l, "Tooltip") {
                findings.push(format!("{root}:{n}: re-exports `Tooltip`"));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-31] the retired tooltip doors: {} findings\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source census over every crates/*/src, crates/*/tests and examples .rs file (code only): no `fn tooltip_text(&self)` override and no `Tooltip::new(` carrier construction — a tooltip is declared through MountCtx::tooltip
#[test]
fn no_widget_declares_a_tooltip_through_a_retired_door() {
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
    let me = file!().rsplit(['/', '\\']).next().unwrap_or("");
    for f in files {
        if f.file_name().is_some_and(|n| n == me) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        for (n, l) in code(&text) {
            for needle in ["fn tooltip_text(&self)", "Tooltip::new("] {
                if l.contains(needle) {
                    findings.push(format!("{}:{n}: `{needle}`", rel(&f)));
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-31] {} sites declare a tooltip through a retired door:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source presence (code only): openapp-widget mount.rs declares `pub fn tooltip(` on MountCtx taking `impl Into<crate::MaybeSignal<String>>`; openapp-widgets button.rs and avatar.rs each call `mount.tooltip(` (their builders declare through the one door)
#[test]
fn button_and_avatar_declare_through_mountctx_tooltip() {
    let mut findings = Vec::new();
    let mount = read("crates/openapp-widget/src/mount.rs");
    if !code(&mount)
        .iter()
        .any(|(_, l)| l.contains("pub fn tooltip(") && l.contains("MaybeSignal<String>"))
    {
        findings.push("crates/openapp-widget/src/mount.rs: no `MountCtx::tooltip(text: impl Into<MaybeSignal<String>>)`".to_owned());
    }
    for path in [
        "crates/openapp-widgets/src/button.rs",
        "crates/openapp-widgets/src/avatar.rs",
    ] {
        if !code(&read(path))
            .iter()
            .any(|(_, l)| l.contains("mount.tooltip("))
        {
            findings.push(format!(
                "{path}: does not declare its tooltip through `mount.tooltip(..)`"
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-31] the one door: {} findings\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=CONTROL — the readers drop comments and match whole words (Tooltip ≠ TooltipOverlay)
#[test]
fn the_census_reads_code_words() {
    assert_eq!(code("x // Tooltip")[0].1.trim(), "x");
    assert!(has_word("pub use a::{Tooltip, B};", "Tooltip"));
    assert!(!has_word(
        "pub use a::{TooltipOverlay, TooltipTarget};",
        "Tooltip"
    ));
}
