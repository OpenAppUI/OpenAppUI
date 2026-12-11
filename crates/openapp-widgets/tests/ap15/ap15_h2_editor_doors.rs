//! Heat 2 lane C (text editors) — AP#15 source-census arms for U6-7, U6-11
//! and U5-12 (`docs/build/style-axes/reports/heat2/PLAN.md`).
//!
//! Each arm scans production source (comments and inline `#[cfg(test)] mod`
//! bodies blanked by the one source-presence lexer, `xtask::walk::lex`),
//! reports every offender as `file:line — what`, keeps no allow list, and is
//! GREEN only at zero. The scanners run over inline fixtures first (an
//! offender control and a clean control) so a scanner that stopped seeing its
//! pattern cannot pass vacuously.
//!
//! - U6-7: Text's public selection is the editors' `Range<usize>` (no
//!   `(usize, usize)` in `Text::selection` / `Text::selection_signal`); text.rs
//!   declares `fn accessibility_text`; Text paints its highlight through
//!   `selection_paint::paint_selection_highlight` (no `.fill_rect(` of its own).
//! - U6-11: ONE positional contract over the six editor handles (TextField,
//!   TextArea, RichTextField, RichTextArea, CodeArea and — heat 3 lane C, the
//!   RDA lease lifted — RichDocArea): every contract method exists on all six,
//!   ungated, with one return shape in each editor's position unit; no `edit`
//!   or `set_selection` second spelling. The arm prints the asymmetric diff.
//! - U5-12: no editor's `fn accessibility_actions` body calls
//!   `accessibility_text()` (the producer runs only for the publisher), and
//!   code_area.rs assembles no `AxTextRun { … }` literal of its own (its runs
//!   come from `text_ax::line_text_content_geom`).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

fn widgets_src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn read(rel: &str) -> String {
    let p = widgets_src().join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// Line-aligned lexed views: `prod` = comments blanked (literals kept),
/// `code` = comments and literals blanked (brace analysis). Inline
/// `#[cfg(test)] mod name { … }` bodies are blanked in both.
struct Views {
    prod: Vec<String>,
    code: Vec<String>,
}

fn views(src: &str) -> Views {
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let mut prod: Vec<String> = lexed
        .without_comments()
        .split('\n')
        .map(str::to_owned)
        .collect();
    let mut code: Vec<String> = lexed.code().split('\n').map(str::to_owned).collect();
    let mut i = 0;
    while i < code.len() {
        let attr = code[i].trim_start().starts_with("#[cfg(test)]");
        let opens_mod = |l: &str| {
            let t = l
                .trim_start()
                .trim_start_matches("#[cfg(test)]")
                .trim_start();
            (t.starts_with("mod ") || t.starts_with("pub mod ") || t.starts_with("pub(crate) mod "))
                && t.contains('{')
        };
        if attr && (opens_mod(&code[i]) || code.get(i + 1).is_some_and(|n| opens_mod(n))) {
            let (mut depth, mut opened, mut j) = (0i32, false, i);
            while j < code.len() {
                for c in code[j].chars() {
                    if c == '{' {
                        depth += 1;
                        opened = true;
                    } else if c == '}' {
                        depth -= 1;
                    }
                }
                prod[j].clear();
                code[j].clear();
                if opened && depth <= 0 {
                    break;
                }
                j += 1;
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    Views { prod, code }
}

/// The line span `[open, close]` of the brace block whose header starts at
/// line `at` (the first `{` at or after it), by brace depth over `code`.
fn block_span(code: &[String], at: usize) -> Option<(usize, usize)> {
    let (mut depth, mut opened) = (0i32, false);
    for (j, line) in code.iter().enumerate().skip(at) {
        for c in line.chars() {
            if c == '{' {
                depth += 1;
                opened = true;
            } else if c == '}' {
                depth -= 1;
            }
        }
        if opened && depth <= 0 {
            return Some((at, j));
        }
        // A `;`-terminated declaration (no body) before any brace.
        if !opened && line.trim_end().ends_with(';') {
            return None;
        }
    }
    None
}

/// One public method of a handle: name, 1-based line, signature up to its
/// body, and whether a test-only `cfg` gates it.
#[derive(Debug, Clone)]
struct Method {
    line: usize,
    sig: String,
    gated: bool,
}

/// Every `pub fn` declared at the top level of the inherent `impl … <ty><…>`
/// blocks of `src` (trait impls `impl X for <ty>` excluded).
fn handle_methods(src: &str, ty: &str) -> std::collections::BTreeMap<String, Method> {
    let v = views(src);
    let mut out = std::collections::BTreeMap::new();
    let mut i = 0;
    while i < v.code.len() {
        let t = v.code[i].trim_start();
        let is_impl = t.starts_with("impl") && {
            let header = t.split('{').next().unwrap_or("");
            let words: Vec<&str> = header
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .filter(|w| !w.is_empty())
                .collect();
            !words.contains(&"for") && words.contains(&ty)
        };
        if !is_impl {
            i += 1;
            continue;
        }
        let Some((open, close)) = block_span(&v.code, i) else {
            i += 1;
            continue;
        };
        let mut depth = 0i32;
        for j in open..=close {
            let depth_before = depth;
            for c in v.code[j].chars() {
                if c == '{' {
                    depth += 1;
                } else if c == '}' {
                    depth -= 1;
                }
            }
            let line = v.prod[j].trim_start();
            if depth_before == 1 && line.starts_with("pub fn ") {
                let name: String = line["pub fn ".len()..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let mut sig = String::new();
                for l in &v.prod[j..(j + 10).min(v.prod.len())] {
                    sig.push_str(l.trim());
                    sig.push(' ');
                    if l.contains('{') || l.trim_end().ends_with(';') {
                        break;
                    }
                }
                let sig = sig.split('{').next().unwrap_or("").trim().to_string();
                // Attributes directly above (blank/comment lines blanked by the lexer are skipped).
                let mut k = j;
                let mut gated = false;
                while k > open {
                    k -= 1;
                    let above = v.prod[k].trim();
                    if above.is_empty() {
                        continue;
                    }
                    if !above.starts_with("#[") {
                        break;
                    }
                    if above.starts_with("#[cfg(") && above.contains("test") {
                        gated = true;
                    }
                }
                out.insert(
                    name,
                    Method {
                        line: j + 1,
                        sig,
                        gated,
                    },
                );
            }
        }
        i = close + 1;
    }
    out
}

/// `(1-based line, body text over prod)` of every `fn <name>(` / `fn <name><`
/// in `src` with a body.
fn fn_bodies(src: &str, name: &str) -> Vec<(usize, String)> {
    let v = views(src);
    let mut out = Vec::new();
    for (i, line) in v.code.iter().enumerate() {
        let t = line.trim_start();
        let declares = [format!("fn {name}("), format!("fn {name}<")]
            .iter()
            .any(|p| t.starts_with(p.as_str()) || t.contains(&format!(" {p}")));
        if !declares {
            continue;
        }
        if let Some((open, close)) = block_span(&v.code, i) {
            out.push((i + 1, v.prod[open..=close].join("\n")));
        }
    }
    out
}

/// Every production line of `src` containing `needle` (1-based).
fn lines_with(src: &str, needle: &str) -> Vec<usize> {
    views(src)
        .prod
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains(needle))
        .map(|(i, _)| i + 1)
        .collect()
}

// ─── scanner self-tests (no vacuous pass) ───────────────────────────────────

#[test]
fn scanners_see_their_patterns_on_inline_fixtures() {
    let fixture = r#"
pub struct H;
impl<M: Clone> H<M> {
    /// doc
    pub fn copy(&self) -> bool { true }
    #[cfg(any(test, feature = "__test-support"))]
    pub fn probe(&self) -> u8 { 0 }
    // pub fn commented(&self) {}
    fn private(&self) {}
}
impl<M> Widget for H<M> {
    pub fn not_inherent(&self) {}
    fn accessibility_actions(&self, target: T) -> Table<'_> {
        if self.accessibility_text().is_none() { return Table::default(); }
        Table::default()
    }
}
#[cfg(test)]
mod tests {
    fn accessibility_actions(&self) { self.accessibility_text(); }
    struct X; fn f() { let _ = AxTextRun::new(a, b); }
}
"#;
    let m = handle_methods(fixture, "H");
    assert_eq!(
        m.keys().cloned().collect::<Vec<_>>(),
        ["copy", "probe"],
        "inherent pub fns only, comments skipped"
    );
    assert!(
        m["probe"].gated && !m["copy"].gated,
        "the test-only cfg is seen"
    );
    assert_eq!(m["copy"].sig, "pub fn copy(&self) -> bool");
    let bodies = fn_bodies(fixture, "accessibility_actions");
    assert_eq!(bodies.len(), 1, "the cfg(test) module body is blanked");
    assert!(
        bodies[0].1.contains("accessibility_text()"),
        "the producer call inside the gate is seen"
    );
    assert!(
        lines_with(fixture, "AxTextRun::new(").is_empty(),
        "a run built inside cfg(test) is not production"
    );
    assert_eq!(
        lines_with(
            "fn f() { let _ = AxTextRun::new(a, b); }",
            "AxTextRun::new("
        ),
        [1],
        "a production run is seen"
    );
}

// ─── U6-7 — Selectable Text on the editors' doors ───────────────────────────

#[test]
fn text_selection_is_the_editors_range_and_text_uses_the_shared_doors() {
    let rel = "text.rs";
    let src = read(rel);
    let mut found = Vec::new();
    let methods = handle_methods(&src, "Text");
    for name in ["selection", "selection_signal"] {
        match methods.get(name) {
            None => found.push(format!("{rel} — `Text::{name}` is missing")),
            Some(m) => {
                if m.sig.contains("(usize, usize)") || m.sig.contains("(usize,usize)") {
                    found.push(format!(
                        "{rel}:{} — `Text::{name}` still carries the unordered pair: {}",
                        m.line, m.sig
                    ));
                }
                if !m.sig.contains("Range<usize>") {
                    found.push(format!(
                        "{rel}:{} — `Text::{name}` is not the editors' `Range<usize>`: {}",
                        m.line, m.sig
                    ));
                }
            }
        }
    }
    if fn_bodies(&src, "accessibility_text").is_empty() {
        found.push(format!(
            "{rel} — Text declares no `fn accessibility_text` (AT cannot see or set its selection)"
        ));
    }
    for line in lines_with(&src, ".fill_rect(") {
        found.push(format!(
            "{rel}:{line} — Text paints a highlight rect of its own (the copy of selection_paint)"
        ));
    }
    if lines_with(&src, "paint_selection_highlight(").is_empty() {
        found.push(format!(
            "{rel} — Text does not paint through `selection_paint::paint_selection_highlight`"
        ));
    }
    assert!(
        found.is_empty(),
        "hunt U6-7 — Text's selection is the editors' normalized USV `Range<usize>`, published through \
         text_ax and painted through selection_paint:\n  {}",
        found.join("\n  ")
    );
}

// ─── U6-11 — one positional editor-handle contract ──────────────────────────

/// The six editor handles: the files their inherent `impl` blocks live in
/// (RichDocArea's spread over its module), the handle type, and its POSITION
/// unit (bytes / USV for the five, `DocCaret` for RichDocArea — each editor's
/// documented unit; the contract is positional, not unit-identical).
/// Heat 3 lane C: RichDocAreaHandle joins (the RDA lease lifted).
const HANDLES: &[(&[&str], &str, &str)] = &[
    (&["text_field.rs"], "TextFieldHandle", "usize"),
    (&["text_area.rs"], "TextAreaHandle", "usize"),
    (&["rich_text_field.rs"], "RichTextFieldHandle", "usize"),
    (&["rich_text_area.rs"], "RichTextAreaHandle", "usize"),
    (&["code_area.rs"], "CodeAreaHandle", "usize"),
    (
        &["rich_doc_area.rs", "rich_doc_area/"],
        "RichDocAreaHandle",
        "DocCaret",
    ),
];

/// The shared contract: method name + the return shape every handle spells
/// (`None` = presence only; `{P}` = the handle's position unit).
const CONTRACT: &[(&str, Option<&str>)] = &[
    ("replace", Some("-> Result<{P}, TextError>")),
    ("set_text", None),
    ("clear", None),
    ("text", Some("TextView")),
    ("length", Some("-> usize")),
    ("select", Some("range: Range<{P}>")),
    ("select_all", None),
    ("caret", None),
    ("copy", Some("-> bool")),
    ("cut", Some("-> bool")),
    ("paste", Some("-> bool")),
    ("widget_id", Some("Option<WidgetId>")),
    ("caret_signal", Some("ReadSignal<")),
    ("selection_signal", Some("ReadSignal<Option<Range<{P}>>>")),
    ("has_focus_signal", Some("ReadSignal<bool>")),
    ("text_signal", Some("ReadSignal<openapp_text::TextView>")),
    ("length_signal", Some("ReadSignal<usize>")),
];

/// Every `.rs` under `rel` (a file, or a directory ending in `/`).
fn source_files(rel: &str) -> Vec<String> {
    if !rel.ends_with('/') {
        return vec![rel.to_string()];
    }
    fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("readable source dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                walk(&path, base, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(
                    path.strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    let mut out = Vec::new();
    walk(&widgets_src().join(rel), &widgets_src(), &mut out);
    out.sort();
    out
}

#[test]
fn the_six_editor_handles_share_one_positional_contract() {
    let mut found = Vec::new();
    for (rels, ty, unit) in HANDLES {
        let mut methods = std::collections::BTreeMap::new();
        for rel in rels.iter().flat_map(|r| source_files(r)) {
            for (name, m) in handle_methods(&read(&rel), ty) {
                methods.insert(name, (rel.clone(), m));
            }
        }
        let home = rels[0];
        assert!(
            !methods.is_empty(),
            "{home}: no inherent `impl {ty}` found — the scanner lost the handle"
        );
        for (name, shape) in CONTRACT {
            match methods.get(*name) {
                None => found.push(format!("{home} — {ty} lacks `{name}`")),
                Some((rel, m)) => {
                    if m.gated {
                        found.push(format!("{rel}:{} — {ty}::{name} is test-gated", m.line));
                    }
                    if let Some(shape) = shape {
                        let shape = shape.replace("{P}", unit);
                        if !m.sig.replace(' ', "").contains(&shape.replace(' ', "")) {
                            found.push(format!(
                                "{rel}:{} — {ty}::{name} does not spell `{shape}`: {}",
                                m.line, m.sig
                            ));
                        }
                    }
                }
            }
        }
        for second in ["edit", "set_selection"] {
            if let Some((rel, m)) = methods.get(second) {
                found.push(format!(
                    "{rel}:{} — {ty}::{second} is a second spelling beside the contract's `replace` / `select`: {}",
                    m.line, m.sig
                ));
            }
        }
    }
    assert!(
        found.is_empty(),
        "hunts U6-11 + heat 3 lane C — the six editor handles' asymmetric contract diff ({} finding(s)); one \
         name and one return shape per capability (positions in each editor's unit):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

// ─── U5-12 — the AX action gate does not run the producer ───────────────────

const EDITORS: &[&str] = &[
    "text_field.rs",
    "text_area.rs",
    "rich_text_field.rs",
    "rich_text_area.rs",
    "code_area.rs",
    "text.rs",
];

#[test]
fn no_editor_action_gate_calls_the_ax_text_producer() {
    let mut found = Vec::new();
    let mut gates = 0;
    for rel in EDITORS {
        let src = read(rel);
        for (line, body) in fn_bodies(&src, "accessibility_actions") {
            gates += 1;
            if body.contains("accessibility_text()") || body.contains("accessibility_text ()") {
                found.push(format!(
                    "{rel}:{line} — `accessibility_actions` calls `accessibility_text()` (the producer runs at \
                     dispatch and rewrites the published carving)"
                ));
            }
        }
    }
    assert!(
        gates >= 5,
        "the scanner lost the editors' action gates (saw {gates})"
    );
    let rel = "code_area.rs";
    for line in lines_with(&read(rel), "AxTextRun::new(") {
        found.push(format!("{rel}:{line} — CodeArea assembles an `AxTextRun` beside text_ax::line_text_content_geom"));
    }
    assert!(
        found.is_empty(),
        "hunt U5-12 — the action gates take a cheap predicate and CodeArea's runs come from the shared \
         assembler:\n  {}",
        found.join("\n  ")
    );
}
