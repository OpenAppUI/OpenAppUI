//! **w6-04a2b — CodeArea and RichDocArea join the one caret view; one caret
//! width.**
//!
//! After w6-04a2a the four pull editors mount through `editor::caret::declaration`;
//! CodeArea and RichDocArea still built their own `CaretView` over their
//! stamped rects, and the caret's width was four numbers: 1.0 (the four), 1.5
//! (the FindBar's fields, `.caret_width(1.5)`), 2.0 (CodeArea's literal and
//! RichDocArea's `CARET_W`), with no source reason for any of them.
//!
//! The rule (w6-04a2's rulings G1 / G3): exactly ONE `CaretView`
//! construction site in openapp-widgets (`editor::caret::declaration`), every
//! editor mounts through it, and no editor declares or is handed its own caret
//! width — the width is the theme's `caret_width`.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use crate::rda_source;
fn src_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// A source file with its `//` comment lines dropped.
fn code(path: &std::path::Path) -> String {
    xtask::walk::lex(
        &rda_source::read_to_string(path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display())),
    )
    .expect("source-presence input must lex")
    .without_comments()
    .lines()
    .collect::<Vec<_>>()
    .join("\n")
}

fn crate_sources() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push((
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                    code(&path),
                ));
            }
        }
    }
    let mut out = Vec::new();
    walk(&src_dir(), &src_dir(), &mut out);
    out.sort();
    out
}

#[test]
fn one_caret_view_construction_and_no_editor_owns_a_caret_width() {
    let sources = crate_sources();
    let mut findings = Vec::new();

    // (b) exactly ONE CaretView construction site, in editor/caret.rs.
    let sites: Vec<String> = sources
        .iter()
        .flat_map(|(file, s)| {
            // A `-> …CaretView {` return type (a fn signature) constructs
            // nothing; only `CaretView::new(` and a struct literal do.
            let s = s
                .replace("-> openapp_widget::CaretView {", "")
                .replace("-> CaretView {", "");
            ["CaretView::new(", "CaretView {"]
                .into_iter()
                .filter(move |needle| s.contains(needle))
                .map(move |needle| format!("{file} (`{needle}…`)"))
        })
        .collect();
    if sites.len() != 1 || !sites[0].starts_with("editor/caret.rs") {
        findings.push(format!(
            "CaretView is constructed at {} site(s): [{}] — exactly one, `editor::caret::declaration`",
            sites.len(),
            sites.join(", ")
        ));
    }
    for file in ["code_area.rs", "rich_doc_area.rs"] {
        if !code(&src_dir().join(file)).contains("editor::caret::declaration(") {
            findings.push(format!(
                "{file}: never calls `editor::caret::declaration(…)` — the one caret mount"
            ));
        }
    }

    // G3: no editor declares or is handed a caret width of its own.
    for (file, s) in &sources {
        for needle in [
            "const CARET_W:",
            "const CARET_WIDTH:",
            ".caret_width(",
            "fn caret_width(",
        ] {
            if s.contains(needle) {
                findings.push(format!(
                    "src/{file}: `{needle}…` — the caret's width is the theme's `caret_width`"
                ));
            }
        }
    }
    if code(&src_dir().join("code_area.rs")).contains(", 2.0, lh)") {
        findings.push("code_area.rs: a 2.0-wide caret literal — the caret's width is the theme's `caret_width`".to_owned());
    }

    assert!(
        findings.is_empty(),
        "w6-04a2b — one caret view, one caret width:\n  {}",
        findings.join("\n  ")
    );
}
