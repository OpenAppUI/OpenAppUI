//! **The caret is read at its placement** (card `w5-141b1`, the G4 census).
//!
//! The caret carries an affinity: at a direction boundary or a soft wrap one
//! offset names two places, and the caret's own reads must ask for the place
//! it stands at — `caret_rect_at` / `line_box_for_byte_at`. A bare
//! `.caret_rect(` or `.line_box_for_byte(` in the four field / area editors,
//! their substrate (`editor/`) or the paragraph cache they read through
//! answers the Downstream place whatever the caret's affinity: the caret (or
//! its IME anchor, its blink sliver, its reveal) would stand on the other side
//! of a boundary, or on the other row of a wrap.
//!
//! Production code only (test modules are skipped by brace depth, never by
//! cutting the file at the first one); comments are skipped.
//!
//! RED before the card (measured on the base 0bf8c576f3): 12 bare reads —
//! the two areas' painted caret and line box (4), the paragraph cache's caret
//! x and the resolver's sliver (4), ↑ / ↓ (3), `EditorCore`'s line box (1).
//!
//! Card `w5-141b2` adds RichDocArea and CodeArea, and for those two the hit
//! too: a bare `.hit_test(` / `hit_test_paragraph(` answers an offset without
//! its place, so a click lands Downstream whatever side it was on (the four
//! field / area editors read the placed hit since `w5-141b1`). RED before
//! that card (its plan gate, base 12b49c4efe): 8 bare caret reads (RichDocArea
//! 5, CodeArea 3) and 5 bare hits (RichDocArea 4, CodeArea 1).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::rda_source;
use std::path::PathBuf;

/// The files whose caret reads the census covers.
fn files() -> Vec<PathBuf> {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files: Vec<PathBuf> = [
        "text_field.rs",
        "rich_text_field.rs",
        "text_area.rs",
        "rich_text_area.rs",
        "field_paragraph_cache.rs",
        "rich_doc_area.rs",
        "code_area.rs",
    ]
    .iter()
    .map(|f| src.join(f))
    .collect();
    let mut editor: Vec<PathBuf> = std::fs::read_dir(src.join("editor"))
        .expect("the editor substrate")
        .map(|e| e.expect("an entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    editor.sort();
    files.extend(editor);
    files
}

/// The editors that place a click through the census (card `w5-141b2`):
/// their hit must be the placed one.
const PLACED_HIT_FILES: [&str; 2] = ["rich_doc_area.rs", "code_area.rs"];

/// `(line number, line)` of `text`'s production code: every `#[cfg(test)]`
/// item is skipped to its end (its `;` or its closing brace), comments are
/// dropped.
fn production_lines(text: &str) -> Vec<(usize, String)> {
    // Comments are blanked by the one lexer (`xtask::walk`).
    let lexed = xtask::walk::lex(text).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim_start();
        if t.starts_with("#[cfg(test)]") {
            // Skip the attributed item: to the `;` of a one-line item, or to
            // the brace that closes its first `{`.
            let mut depth = 0i32;
            let mut opened = false;
            i += 1;
            while i < lines.len() {
                let l = lines[i];
                for c in l.chars() {
                    match c {
                        '{' => {
                            depth += 1;
                            opened = true;
                        }
                        '}' => depth -= 1,
                        _ => {}
                    }
                }
                let ends = (opened && depth <= 0) || (!opened && l.trim_end().ends_with(';'));
                i += 1;
                if ends {
                    break;
                }
            }
            continue;
        }
        if !t.is_empty() {
            out.push((i + 1, lines[i].to_owned()));
        }
        i += 1;
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=conformance; mechanism=source census over the production code of TextField, RichTextField, TextArea, RichTextArea, RichDocArea, CodeArea, editor/*.rs and field_paragraph_cache.rs: no bare `.caret_rect(` / `.line_box_for_byte(` read — every caret read asks for the caret's placement (`caret_rect_at` / `line_box_for_byte_at`); in RichDocArea and CodeArea no bare `.hit_test(` / `hit_test_paragraph(` — a click is placed (`hit_test_paragraph_placed`)
#[test]
fn no_caret_read_ignores_the_caret_affinity() {
    let mut findings = Vec::new();
    for file in files() {
        let text = rda_source::read_to_string(&file).expect("a source file");
        let name = file
            .strip_prefix(env!("CARGO_MANIFEST_DIR"))
            .unwrap_or(&file)
            .display()
            .to_string();
        for (n, line) in production_lines(&text) {
            for needle in [".caret_rect(", ".line_box_for_byte("] {
                if line.contains(needle) {
                    findings.push(format!(
                        "{name}:{n}: `{}` reads the Downstream place whatever the affinity",
                        needle.trim_start_matches('.').trim_end_matches('(')
                    ));
                }
            }
            if PLACED_HIT_FILES.iter().any(|f| file.ends_with(f)) {
                for needle in [".hit_test(", "hit_test_paragraph("] {
                    if line.contains(needle) {
                        findings.push(format!("{name}:{n}: `{}` answers an offset without its place (use hit_test_paragraph_placed)", needle.trim_start_matches('.').trim_end_matches('(')));
                    }
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-141b1 / w5-141b2] {} caret reads ignore the caret's affinity (use caret_rect_at / line_box_for_byte_at with the placement):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=conformance; mechanism=CONTROL — the census reader skips a #[cfg(test)] module by brace depth and keeps the production code after it, and drops comments
#[test]
fn the_census_reads_past_a_test_module() {
    let src = "fn a() { x.caret_rect(b); }\n#[cfg(test)]\nmod tests {\n    fn t() { x.caret_rect(b); }\n}\n// x.caret_rect(c)\nfn z() { y.line_box_for_byte(b); }\n";
    let lines = production_lines(src);
    assert_eq!(
        lines.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        vec![1, 7]
    );
}
