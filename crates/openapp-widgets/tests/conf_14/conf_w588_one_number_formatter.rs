//! **One number formatter — the source arm** (card `w5-88`).
//!
//! A locale's number symbols (decimal mark, group mark, digits) are known in ONE
//! place, `openapp_i18n::format::number::symbols`; no widget probes the formatter
//! for them or keeps a table of its own. RED before the card: NumberField's
//! `number::cldr` module probed `format::number` into a private symbol cache
//! (`symbols_for` / `probe_symbols` / `shape_ascii`).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=a locale's number symbols come from openapp_i18n::format::number::symbols only — no widget module probes the formatter or keeps a symbol table
#[test]
fn number_symbols_have_one_home_in_openapp_i18n() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut findings = Vec::new();
    if manifest.join("src/number/cldr.rs").exists() {
        findings.push(
            "openapp-widgets/src/number/cldr.rs exists — a second home for number symbols"
                .to_owned(),
        );
    }
    let mut files = Vec::new();
    rust_files(&manifest.join("src"), &mut files);
    assert!(
        files.len() > 50,
        "the source walk found only {} files",
        files.len()
    );
    for path in files {
        let text = std::fs::read_to_string(&path).expect("read source");
        for needle in [
            "fn symbols_for(",
            "fn probe_symbols(",
            "fn shape_ascii(",
            "struct LocaleSymbols",
        ] {
            if text.contains(needle) {
                findings.push(format!(
                    "{}: `{needle}` — number symbols outside openapp-i18n",
                    path.display()
                ));
            }
        }
    }
    let i18n = std::fs::read_to_string(manifest.join("../openapp-i18n/src/format/number.rs"))
        .expect("read openapp-i18n number.rs");
    if !i18n.contains("pub fn symbols(") {
        findings.push(
            "openapp_i18n::format::number has no `pub fn symbols(` — the one home".to_owned(),
        );
    }
    assert!(
        findings.is_empty(),
        "[w5-88 one home]\n{}",
        findings.join("\n")
    );
}

/// The code of `text`, comments blanked by the one lexer (`xtask::walk`).
fn code_lines(text: &str) -> Vec<String> {
    xtask::walk::lex(text)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .map(str::to_owned)
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=the click tolerance is decided in ONE function (caret_edit::ClickTolerance, reading openapp_widget::drag::DRAG_THRESHOLD_PX); the four editors that extend a drag arm it and ask it, and compare no distance themselves
#[test]
fn the_click_tolerance_is_decided_in_caret_edit_only() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut findings = Vec::new();
    let caret_edit = std::fs::read_to_string(manifest.join("src/editor/selection.rs"))
        .expect("read selection.rs");
    if !squash(&caret_edit).contains(&squash("pub(crate) struct ClickTolerance"))
        || !squash(&caret_edit).contains(&squash("openapp_widget::drag::DRAG_THRESHOLD_PX"))
    {
        findings.push("selection.rs: no `ClickTolerance` reading `openapp_widget::drag::DRAG_THRESHOLD_PX` — the one decision".to_owned());
    }
    for editor in [
        "text_field.rs",
        "text_area.rs",
        "rich_text_field.rs",
        "rich_text_area.rs",
    ] {
        let text = std::fs::read_to_string(manifest.join("src").join(editor)).expect("read editor");
        let code = code_lines(&text);
        if !squash(&text).contains(&squash("crate::editor::selection::handle_pointer(")) {
            findings.push(format!(
                "{editor}: pointer selection must use the shared lifecycle"
            ));
        }
        // The drag arms and the extend wrapper compare no distance of their own.
        for (i, line) in code.iter().enumerate() {
            let arm = squash(line).contains(&squash("UiEvent::MouseMove {"))
                || squash(line).contains(&squash("UiEvent::MouseUp {"))
                || squash(line).contains(&squash("fn extend_selection_dragging("));
            if !arm {
                continue;
            }
            for body in &code[i..(i + 25).min(code.len())] {
                if ["DRAG_THRESHOLD_PX", ".abs()", "hypot(", "distance("]
                    .iter()
                    .any(|n| body.contains(n))
                {
                    findings.push(format!(
                        "{editor}: a distance compared outside the click tolerance: `{}`",
                        body.trim()
                    ));
                }
            }
        }
    }
    let selection_code = code_lines(&caret_edit);
    assert!(
        squash(&caret_edit).contains(&squash("state.arm(*pos);")),
        "shared press must arm click tolerance"
    );
    assert_eq!(
        selection_code
            .iter()
            .filter(|line| squash(line).contains(&squash("editor.extend_drag(*pos)")))
            .count(),
        2,
        "shared move and release must both use the same drag extension"
    );
    let core =
        std::fs::read_to_string(manifest.join("src/editor/mod.rs")).expect("read EditorCore");
    assert!(squash(&core).contains(&squash("let state = self.selection_model();\n        if !state.left_tolerance(pos) { return false; }")),
        "the shared extension must ask the click tolerance before resolving or changing selection");
    let mut files = Vec::new();
    rust_files(&manifest.join("src"), &mut files);
    for path in files {
        if path.ends_with("selection.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("read source");
        if code_lines(&text)
            .iter()
            .any(|l| squash(l).contains(&squash("DRAG_THRESHOLD_PX")))
        {
            findings.push(format!(
                "{}: reads DRAG_THRESHOLD_PX — the click rule lives in caret_edit::ClickTolerance",
                path.display()
            ));
        }
    }
    findings.sort();
    findings.dedup();
    assert!(
        findings.is_empty(),
        "[w5-88 one click tolerance]\n{}",
        findings.join("\n")
    );
}

/// Whitespace-free, without a trailing comma before `)` / `}`: a needle reads
/// the same whatever rustfmt's layout.
fn squash(s: &str) -> String {
    s.split_whitespace()
        .collect::<String>()
        .replace(",)", ")")
        .replace(",}", "}")
}
