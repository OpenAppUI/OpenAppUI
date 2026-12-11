//! **One context-menu door** (card `w5-192`; w7-16 "one door per capability").
//!
//! w7-16 put six hosts — TextField, TextArea, RichTextField, RichTextArea,
//! CodeArea, Button — on ONE policy door,
//! `context_menu(impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu>)`.
//! RichDocArea kept a document-typed twin,
//! `context_menu(impl Fn(&DocMenuRequest, DocMenuDefaults) -> Option<DocContextMenu>)`:
//! a second request, a second defaults type, a second answer type. A
//! document editor's extra facts (the block, the table cell, the inline
//! object under the pointer) are a RICHER REQUEST, not a different door.
//!
//! The arms (source presence, comment-blind — AP#15):
//!
//! 1. Every `pub fn context_menu(` in openapp-widgets has ONE signature
//!    shape. The arm prints every signature with its file:line.
//! 2. The twin's three types are gone, and neither the widgets crate root
//!    nor the `openapp` umbrella re-exports them.
//! 3. Every host of the door has the whole capability: the policy door, the
//!    opt-out (`no_context_menu`) and the one row-activation event
//!    (`context_menu_activated`) its keyed rows report through.
//!
//! RED before the card (sniff c31006b190): arm 1 — two shapes (six hosts on
//! `MenuRequest`, RichDocArea on `DocMenuRequest`); arm 2 — three live types,
//! re-exported in both crates; arm 3 — RichDocArea has no
//! `no_context_menu`, Button has no `context_menu_activated`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::rda_source;
use std::path::{Path, PathBuf};

fn src_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every `.rs` file under `dir`, sorted.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).expect("a source dir") {
            let p = e.expect("an entry").path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// `text` with every comment blanked by the one lexer (line structure kept).
fn code_lines(text: &str) -> Vec<String> {
    xtask::walk::lex(text)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Every `pub fn <name>(` signature in `text`: `(line, signature)`, the
/// signature running from its `pub fn` line to the line holding the body's
/// `{`, whitespace collapsed (a trailing comma before `)` dropped, so a
/// multi-line signature reads as its one-line twin).
fn signatures(text: &str, name: &str) -> Vec<(usize, String)> {
    let lines = code_lines(text);
    // Shared trait methods omit `pub`, so the needle matches `fn` alone.
    let needle = format!("fn {name}(");
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if !l.contains(&needle) {
            continue;
        }
        let mut sig = String::new();
        for l in &lines[i..] {
            let head = l.split('{').next().unwrap_or("");
            sig.push_str(head);
            sig.push(' ');
            if l.contains('{') || l.trim_end().ends_with(';') {
                break;
            }
        }
        let sig = sig.split_whitespace().collect::<Vec<_>>().join(" ");
        out.push((i + 1, sig.replace("( ", "(").replace(", )", ")")));
    }
    out
}

/// A signature's SHAPE: the parameter list after the receiver and the return
/// type, with the closure parameter's name dropped (`policy:` / `menu:`).
fn shape(sig: &str) -> String {
    let after = sig.split_once('(').map_or(sig, |(_, rest)| rest);
    let after = after
        .trim_start_matches("mut self,")
        .trim_start_matches("self,")
        .trim_start();
    match after.split_once(':') {
        Some((_, rest)) => rest.trim().to_owned(),
        None => after.to_owned(),
    }
}

fn rel(p: &Path) -> String {
    p.strip_prefix(env!("CARGO_MANIFEST_DIR"))
        .unwrap_or(p)
        .display()
        .to_string()
}

// The boundary is public declarations; inherent copies still count as extra
// doors.
fn declared_signatures(text: &str, name: &str) -> Vec<(usize, String)> {
    use syn::{spanned::Spanned, visit::Visit};
    struct Declarations<'a> {
        name: &'a str,
        lines: std::collections::BTreeSet<usize>,
    }
    impl<'ast> Visit<'ast> for Declarations<'_> {
        fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
            if matches!(item.vis, syn::Visibility::Public(_)) {
                for member in &item.items {
                    if let syn::TraitItem::Fn(method) = member {
                        if method.sig.ident == self.name {
                            self.lines.insert(method.sig.span().start().line);
                        }
                    }
                }
            }
            syn::visit::visit_item_trait(self, item);
        }
        fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
            if item.trait_.is_none() {
                for member in &item.items {
                    if let syn::ImplItem::Fn(method) = member {
                        if matches!(method.vis, syn::Visibility::Public(_))
                            && method.sig.ident == self.name
                        {
                            self.lines.insert(method.sig.span().start().line);
                        }
                    }
                }
            }
            syn::visit::visit_item_impl(self, item);
        }
    }
    let mut declared = Declarations {
        name,
        lines: Default::default(),
    };
    declared.visit_file(&syn::parse_file(text).expect("source parses, fail closed"));
    signatures(text, name)
        .into_iter()
        .filter(|(line, _)| declared.lines.contains(line))
        .collect()
}

/// The hosts of the door: `(file, signature)` for every `pub fn context_menu(`.
fn hosts() -> Vec<(PathBuf, usize, String)> {
    let mut out = Vec::new();
    for f in rust_files(&src_dir()) {
        let text = rda_source::read_to_string(&f).expect("a source file");
        for (n, sig) in declared_signatures(&text, "context_menu") {
            out.push((f.clone(), n, sig));
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source census over openapp-widgets/src: every `pub fn context_menu(` signature (pub fn line to body brace, comments dropped) has ONE shape — the parameter list after the receiver and the return type, the closure's name dropped; the failure prints every signature with file:line grouped by shape
#[test]
fn every_context_menu_door_has_one_shape() {
    let hosts = hosts();
    // There is exactly one shared declaration.
    assert_eq!(
        hosts.len(),
        1,
        "the census finds exactly one shared policy declaration"
    );
    let mut shapes: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for (f, n, sig) in &hosts {
        shapes
            .entry(shape(sig))
            .or_default()
            .push(format!("{}:{n}: {sig}", rel(f)));
    }
    if shapes.len() != 1 {
        let listing: Vec<String> = shapes
            .iter()
            .map(|(s, sites)| {
                format!(
                    "shape `{s}` ({} hosts):\n  {}",
                    sites.len(),
                    sites.join("\n  ")
                )
            })
            .collect();
        panic!(
            "[w5-192] the context-menu door has {} shapes, want 1:\n{}",
            shapes.len(),
            listing.join("\n")
        );
    }
}

/// The document-typed twin's types.
const TWIN: [&str; 3] = ["DocMenuRequest", "DocMenuDefaults", "DocContextMenu"];

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=AP#15 source presence: no `pub struct` of DocMenuRequest / DocMenuDefaults / DocContextMenu in openapp-widgets/src; neither openapp-widgets/src/lib.rs nor openapp/src/lib.rs names it in code
#[test]
fn the_documents_twin_types_are_gone() {
    let mut findings = Vec::new();
    for f in rust_files(&src_dir()) {
        let text = rda_source::read_to_string(&f).expect("a source file");
        for (n, l) in code_lines(&text).iter().enumerate() {
            for t in TWIN {
                if l.contains(&format!("pub struct {t} "))
                    || l.contains(&format!("pub struct {t}{{"))
                    || l.trim_end().ends_with(&format!("pub struct {t}"))
                {
                    findings.push(format!("{}:{}: `{t}` is still a type", rel(&f), n + 1));
                }
            }
        }
    }
    let umbrella = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp/src/lib.rs");
    for root in [src_dir().join("lib.rs"), umbrella] {
        let text = rda_source::read_to_string(&root).expect("a crate root");
        for (n, l) in code_lines(&text).iter().enumerate() {
            for t in TWIN {
                if l.split(|c: char| !c.is_alphanumeric() && c != '_')
                    .any(|w| w == t)
                {
                    findings.push(format!("{}:{}: re-exports `{t}`", root.display(), n + 1));
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-192] the document's twin door: {} findings\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=source census: every openapp-widgets/src file declaring `pub fn context_menu(` also declares `pub fn no_context_menu(` (the opt-out) and `pub fn context_menu_activated(` (the one event its keyed rows report through)
#[test]
fn every_host_has_the_whole_capability() {
    let mut findings = Vec::new();
    let mut files: Vec<PathBuf> = hosts().into_iter().map(|(f, _, _)| f).collect();
    files.dedup();
    for f in files {
        let text = rda_source::read_to_string(&f).expect("a source file");
        for door in ["no_context_menu", "context_menu_activated"] {
            if declared_signatures(&text, door).is_empty() {
                findings.push(format!(
                    "{}: hosts `context_menu` but has no `pub fn {door}(`",
                    rel(&f)
                ));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-192] {} hosts miss part of the door\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=conformance; mechanism=CONTROL — the signature reader spans a multi-line signature to its body brace, drops comments, and the shape drops the receiver and the closure's parameter name
#[test]
fn the_census_reads_a_multi_line_signature() {
    let src = "// pub fn context_menu(x: u8) {}\n    pub fn context_menu(\n        mut self,\n        menu: impl Fn(&A, B) -> Option<C> + 'static,\n    ) -> Self {\n";
    let sigs = signatures(src, "context_menu");
    assert_eq!(sigs.len(), 1);
    assert_eq!(sigs[0].0, 2);
    assert_eq!(
        shape(&sigs[0].1),
        "impl Fn(&A, B) -> Option<C> + 'static) -> Self"
    );
    let one_line = "    pub fn context_menu(mut self, policy: impl Fn(&A, B) -> Option<C> + 'static) -> Self {";
    assert_eq!(
        shape(&signatures(one_line, "context_menu")[0].1),
        "impl Fn(&A, B) -> Option<C> + 'static) -> Self"
    );
}

#[test]
fn declaration_census_rejects_inherent_copies_and_ignores_private_trait_forwarders() {
    let source = "pub trait MenuDoor { fn context_menu(self, policy: impl Fn(&A, B) -> Option<C>) -> Self; }\nimpl MenuDoor for Host { fn context_menu(self, policy: impl Fn(&A, B) -> Option<C>) -> Self { self } }";
    assert_eq!(declared_signatures(source, "context_menu").len(), 1);
    assert_eq!(declared_signatures(&format!("{source}\nimpl Other {{ pub fn context_menu(self, policy: impl Fn(&A, B) -> Option<C>) -> Self {{ self }} }}"), "context_menu").len(), 2);
}
