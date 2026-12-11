//! **App chrome over the document is ONE layer type** (card `w7-21a`, stage a
//! of the w7-21 INDEX).
//!
//! RichDocArea offers an app its block chrome through two unrelated surfaces:
//! PAINT hooks (`block_underlay` / `block_overlay`, one boxed closure each)
//! and ONE HIT slot (`drag_policy: Option<Rc<dyn DocDragPolicy>>`). Nothing
//! ties a painted rect to a hit rect, and an app that paints N pieces of
//! chrome composes N claimants into its one policy, deriving the press order
//! by reading its paint order backwards.
//!
//! Stage a: ONE `DocChromeLayer` trait (its rect once, its paint, its drag,
//! its `ChromeZ`), registered as a LIST through `RichDocArea::chrome_layer`;
//! the existing hooks forward into the list. Source-presence arms (AP#15 —
//! the API does not exist before the card); the behavioural legs (two layers,
//! paint = hit, the press place against the built-ins) land with the fix and
//! are proven by its AP#18 run.
//!
//! 1. The surface: `pub trait DocChromeLayer` with `rect`, `paint`, `begin`,
//!    `step`, `finish`; `pub enum ChromeZ { Underlay, Overlay }`;
//!    `pub fn chrome_layer(`; no blanket closure impl (owner ruling A6-15 #1).
//! 2. One storage: the list; the three per-hook slots are gone.
//! 3. One fragment context: `BlockOverlayCtx {` is built in ONE production
//!    place, read by the paint of both bands and by the press.
//! 4. The umbrella re-exports the two new names.
//!
//! RED before the card (sniff b664d838b3): no trait, no enum, no builder; the
//! three slots `drag_policy` / `block_overlay_hook` / `block_underlay_hook`;
//! four `BlockOverlayCtx {` literals (underlay + overlay × continuous +
//! paged), none in the press.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::rda_source;
use std::path::PathBuf;

fn rda() -> String {
    rda_source::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/rich_doc_area.rs"),
    )
    .expect("rich_doc_area.rs")
}

/// `(line, code)` of `text`'s production code: comments dropped, every
/// `#[cfg(test)]` item skipped to its end.
fn production(text: &str) -> Vec<(usize, String)> {
    // Comments are blanked by the one lexer (`xtask::walk`).
    let lexed = xtask::walk::lex(text).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim_start();
        if t.starts_with("#[cfg(test)]") {
            let (mut depth, mut opened) = (0i32, false);
            i += 1;
            while i < lines.len() {
                for c in lines[i].chars() {
                    match c {
                        '{' => {
                            depth += 1;
                            opened = true;
                        }
                        '}' => depth -= 1,
                        _ => {}
                    }
                }
                let ends =
                    (opened && depth <= 0) || (!opened && lines[i].trim_end().ends_with(';'));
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

/// The production code as one whitespace-collapsed string.
fn flat(text: &str) -> String {
    production(text)
        .into_iter()
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=AP#15 source presence over rich_doc_area.rs production code: `pub trait DocChromeLayer` with rect(&ChromeAnchor) -> Option<Rect<Local>>, both Fragment and Page anchor variants, paint, begin, step, finish; `pub enum ChromeZ` with Underlay and Overlay; `pub fn chrome_layer(`; no blanket `impl<..Fn..> DocChromeLayer for`
#[test]
fn the_chrome_layer_surface_exists() {
    let code = flat(&rda());
    let mut missing = Vec::new();
    for needle in [
        "pub trait DocChromeLayer",
        "fn rect(&self, ctx: &ChromeAnchor) -> Option<Rect<Local>>",
        "pub enum ChromeAnchor",
        "Fragment(BlockOverlayCtx)",
        "Page(PageChromeCtx)",
        "fn paint(&self,",
        "fn begin(&self,",
        "fn step(&self, pos: Point<Local>)",
        "fn finish(&self, pos: Point<Local>)",
        "pub enum ChromeZ",
        "Underlay,",
        "Overlay,",
        "pub fn chrome_layer(",
    ] {
        if !code.contains(needle) {
            missing.push(format!("`{needle}`"));
        }
    }
    let blanket = production(&rda())
        .into_iter()
        .filter(|(_, l)| {
            l.contains("DocChromeLayer for") && l.contains("impl<") && l.contains("Fn")
        })
        .map(|(n, l)| format!("rich_doc_area.rs:{n}: a blanket closure impl: {}", l.trim()))
        .collect::<Vec<_>>();
    missing.extend(blanket);
    assert!(
        missing.is_empty(),
        "[w7-21a] the chrome layer surface: {} findings\n{}",
        missing.len(),
        missing.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source presence over rich_doc_area.rs production code: the per-hook storages (`drag_policy: Option<`, `block_overlay_hook:`, `block_underlay_hook:`) are gone and the chrome is ONE list field (`chrome_layers:`)
#[test]
fn the_chrome_is_one_list() {
    let mut findings = Vec::new();
    let prod = production(&rda());
    for slot in [
        "drag_policy: Option<",
        "block_overlay_hook:",
        "block_underlay_hook:",
    ] {
        for (n, l) in &prod {
            if l.trim_start().starts_with(slot) {
                findings.push(format!(
                    "rich_doc_area.rs:{n}: the per-hook slot `{slot}` is still a field"
                ));
            }
        }
    }
    if !prod
        .iter()
        .any(|(_, l)| l.trim_start().starts_with("chrome_layers:"))
    {
        findings.push("rich_doc_area.rs: no `chrome_layers:` list field".to_owned());
    }
    assert!(
        findings.is_empty(),
        "[w7-21a] the chrome storage: {} findings\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source census over rich_doc_area.rs production code: exactly ONE `BlockOverlayCtx {` struct literal (the struct declaration excluded) — the one fragment-context builder the paint of both bands and the press read
#[test]
fn one_place_builds_the_fragment_context() {
    let sites: Vec<String> = production(&rda())
        .into_iter()
        .filter(|(_, l)| {
            l.contains("BlockOverlayCtx {") && !l.contains("pub struct BlockOverlayCtx")
        })
        .map(|(n, l)| format!("rich_doc_area.rs:{n}: {}", l.trim()))
        .collect();
    assert_eq!(
        sites.len(),
        1,
        "[w7-21a] `BlockOverlayCtx` is built in {} places, want 1:\n{}",
        sites.len(),
        sites.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source presence: openapp-widgets lib.rs and the openapp umbrella re-export DocChromeLayer and ChromeZ (code, comments dropped)
#[test]
fn the_umbrella_names_the_layer() {
    let mut findings = Vec::new();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for root in [
        manifest.join("src/lib.rs"),
        manifest.join("../openapp/src/lib.rs"),
    ] {
        let code = flat(&rda_source::read_to_string(&root).expect("a crate root"));
        for name in ["DocChromeLayer", "ChromeZ"] {
            let named = code
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|w| w == name);
            if !named {
                findings.push(format!("{}: does not re-export `{name}`", root.display()));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w7-21a] {} findings\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=CONTROL — the production reader drops comments and a #[cfg(test)] module, and keeps the code after it
#[test]
fn the_census_reads_production_code_only() {
    let src = "struct A;\n// BlockOverlayCtx { x }\n#[cfg(test)]\nmod t {\n    fn f() { BlockOverlayCtx { x }; }\n}\nfn g() { BlockOverlayCtx { y }; }\n";
    let sites: Vec<usize> = production(src)
        .into_iter()
        .filter(|(_, l)| l.contains("BlockOverlayCtx {"))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(sites, vec![7]);
}
