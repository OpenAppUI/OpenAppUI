//! **Unsafe cleanup, lane 2 — every hand-written `unsafe` in shipping code
//! states its precondition.**
//!
//! Shipping code is the `src/` of `openapp` and of every workspace crate it
//! depends on (normal and target dependencies, transitively) — read from the
//! manifests, so a test-only crate (`openapp-widgets-testkit`), `xtask` and
//! the examples are out by construction, never by a list.
//!
//! The rule, per site (the code view: comments and literals blanked):
//!
//! - a site is an `unsafe` keyword opening a block (`unsafe {`) or an impl
//!   (`unsafe impl`); `unsafe fn` / `unsafe extern` / `unsafe trait` and the
//!   `#[unsafe(..)]` attribute are declarations, not sites;
//! - an `unsafe impl` that objc2's class macro requires — inside a
//!   `define_class!` / `declare_class!` invocation — is recognised by the
//!   macro and needs no note;
//! - every other site needs a comment carrying `SAFETY` in its statement:
//!   between the statement's first token and the `unsafe`, or in the run of
//!   comment / attribute lines directly above the statement. The statement is
//!   found by brackets: inside `( .. )` / `[ .. ]` it is the enclosing
//!   expression's statement; inside `{ .. }` (or at file level) it starts after
//!   the last `;` / `,` / `}` at its own depth. One note does not cover the
//!   next statement's block.
//!
//! A second gate pins the plan's openapp-widget ruling by mechanism: its only
//! `unsafe` blocks construct the accesskit adapter (`SubclassingAdapter::new`,
//! or the `macos_from_ns_view` constructor wrapping it).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(crate) fn workspace() -> PathBuf {
    xtask::walk::workspace_root(Path::new(env!("CARGO_MANIFEST_DIR"))).expect("workspace root")
}

/// The workspace crates a manifest depends on: `[dependencies]` and
/// `[target.'..'.dependencies]` (dev- and build-dependencies never ship).
fn normal_dependencies(root: &Path, krate: &str) -> BTreeSet<String> {
    let manifest = std::fs::read_to_string(root.join("crates").join(krate).join("Cargo.toml"))
        .expect("crate manifest");
    let mut deps = BTreeSet::new();
    let mut shipping_section = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            shipping_section = line == "[dependencies]"
                || (line.starts_with("[target") && line.ends_with(".dependencies]"));
            continue;
        }
        if !shipping_section {
            continue;
        }
        let Some((name, _)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.starts_with("openapp") && root.join("crates").join(name).is_dir() {
            deps.insert(name.to_string());
        }
    }
    deps
}

/// `openapp` and its workspace dependency closure.
pub(crate) fn shipping_crates(root: &Path) -> BTreeSet<String> {
    let mut done = BTreeSet::new();
    let mut todo = vec!["openapp".to_string()];
    while let Some(krate) = todo.pop() {
        if done.insert(krate.clone()) {
            todo.extend(normal_dependencies(root, &krate));
        }
    }
    done
}

pub(crate) fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("source dir")
        .map(|e| e.expect("entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// What kind of `unsafe` a site is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Site {
    Block,
    Impl,
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Byte offsets of every `unsafe` keyword in the code view, with its kind;
/// declarations and attributes are skipped.
pub(crate) fn sites(code: &str) -> Vec<(usize, Site)> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find("unsafe").map(|i| i + from) {
        from = at + "unsafe".len();
        if (at > 0 && is_ident(bytes[at - 1])) || bytes.get(from).copied().is_some_and(is_ident) {
            continue;
        }
        if code[..at].trim_end().ends_with("#[") || code[..at].trim_end().ends_with("#![") {
            continue;
        }
        let rest = code[from..].trim_start();
        if rest.starts_with('{') {
            out.push((at, Site::Block));
        } else if rest.starts_with("impl") && !rest.as_bytes().get(4).copied().is_some_and(is_ident)
        {
            out.push((at, Site::Impl));
        }
    }
    out
}

/// The byte spans of every `define_class!` / `declare_class!` invocation.
pub(crate) fn class_macro_spans(code: &str) -> Vec<std::ops::Range<usize>> {
    let bytes = code.as_bytes();
    let mut spans = Vec::new();
    for name in ["define_class!", "declare_class!"] {
        let mut from = 0;
        while let Some(at) = code[from..].find(name).map(|i| i + from) {
            from = at + name.len();
            if at > 0 && is_ident(bytes[at - 1]) {
                continue;
            }
            let Some(open) = code[from..]
                .find(|c: char| !c.is_whitespace())
                .map(|i| i + from)
            else {
                continue;
            };
            let (o, c) = match bytes[open] {
                b'(' => (b'(', b')'),
                b'{' => (b'{', b'}'),
                b'[' => (b'[', b']'),
                _ => continue,
            };
            let mut depth = 0usize;
            let mut end = open;
            while end < bytes.len() {
                if bytes[end] == o {
                    depth += 1;
                } else if bytes[end] == c {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                end += 1;
            }
            spans.push(at..end);
        }
    }
    spans
}

/// The first token of the statement holding byte `at` (see the module docs).
pub(crate) fn statement_start(code: &str, at: usize) -> usize {
    let bytes = code.as_bytes();
    // The innermost unmatched opener before `at`.
    let mut depth = 0usize;
    let mut opener = None;
    for i in (0..at).rev() {
        match bytes[i] {
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' if depth > 0 => depth -= 1,
            b'(' | b'[' | b'{' => {
                opener = Some(i);
                break;
            }
            _ => {}
        }
    }
    if let Some(i) = opener {
        if matches!(bytes[i], b'(' | b'[') {
            return statement_start(code, i);
        }
    }
    let floor = opener.map_or(0, |i| i + 1);
    let mut depth = 0isize;
    let mut start = floor;
    for i in (floor..at).rev() {
        match bytes[i] {
            b'}' if depth == 0 => {
                start = i + 1;
                break;
            }
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' => depth -= 1,
            b';' | b',' if depth == 0 => {
                start = i + 1;
                break;
            }
            _ => {}
        }
    }
    start + code[start..at].len() - code[start..at].trim_start().len()
}

/// The 1-based line of every site in `source` that carries no SAFETY note.
pub(crate) fn unnoted_sites(source: &str) -> Vec<(usize, Site)> {
    let lexed = xtask::walk::lex(source).expect("shipping source lexes");
    let code = lexed.code();
    let comments: Vec<_> = lexed.comments().collect();
    let newlines: Vec<usize> = source
        .bytes()
        .enumerate()
        .filter(|(_, b)| *b == b'\n')
        .map(|(i, _)| i)
        .collect();
    let line_of = |byte: usize| newlines.partition_point(|&nl| nl < byte);
    let lines: Vec<&str> = code.split('\n').collect();
    let comment_lines: BTreeSet<usize> = comments
        .iter()
        .flat_map(|c| {
            line_of(c.range.start)..=line_of(c.range.end.saturating_sub(1).max(c.range.start))
        })
        .collect();
    let safety_on = |line: usize| {
        comments.iter().any(|c| {
            line_of(c.range.start) <= line
                && line <= line_of(c.range.end.saturating_sub(1).max(c.range.start))
                && c.text.contains("SAFETY")
        })
    };
    let classes = class_macro_spans(code);
    let mut out = Vec::new();
    for (at, site) in sites(code) {
        if site == Site::Impl && classes.iter().any(|span| span.contains(&at)) {
            continue;
        }
        let start = statement_start(code, at);
        let mut noted = comments
            .iter()
            .any(|c| start <= c.range.start && c.range.start < at && c.text.contains("SAFETY"));
        // The comment / attribute run directly above the statement.
        let mut line = line_of(start);
        while !noted && line > 0 {
            line -= 1;
            let text = lines[line].trim();
            if text.is_empty() && comment_lines.contains(&line) {
                noted = safety_on(line);
            } else if !(text.starts_with("#[") || text.starts_with("#![")) {
                break;
            }
        }
        if !noted {
            out.push((line_of(at) + 1, site));
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=SAFETY × L1; kind=source-census; mechanism=every `unsafe { .. }` and `unsafe impl` in the src/ of openapp and its workspace dependency closure carries a SAFETY comment in its statement (or the comment run above it); objc2 class-macro impls are recognised by the macro; RED with file:line, no allow-list
#[test]
fn every_unsafe_in_shipping_code_has_a_safety_note() {
    let root = workspace();
    let mut findings = Vec::new();
    let mut seen = 0usize;
    for krate in shipping_crates(&root) {
        let mut files = Vec::new();
        rs_files(&root.join("crates").join(&krate).join("src"), &mut files);
        for file in files {
            let source = std::fs::read_to_string(&file).expect("shipping source");
            seen += sites(xtask::walk::lex(&source).expect("lexes").code()).len();
            for (line, site) in unnoted_sites(&source) {
                let what = match site {
                    Site::Block => "an `unsafe` block",
                    Site::Impl => "an `unsafe impl`",
                };
                findings.push(format!(
                    "{}:{line}: {what} carries no SAFETY note",
                    file.strip_prefix(&root).unwrap_or(&file).display()
                ));
            }
        }
    }
    assert!(seen > 400, "the census reads the shipping sources ({seen} unsafe sites found — the survey counted 477)");
    assert!(
        findings.is_empty(),
        "{} unsafe site(s) in shipping code state no precondition:\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}

// SEAM-TEST-TAXONOMY: cell=SAFETY × L1; kind=mechanism-witness; mechanism=the census rule on synthetic sources — a note in the statement or the run above it covers its block (also through an enclosing macro call's argument list), a note above a DIFFERENT statement does not, a note in a string or a later comment does not, a class-macro `unsafe impl` needs none while a free one does, and `unsafe fn` / `#[unsafe(..)]` are no sites
#[test]
fn the_census_rule_reads_statements_not_lines() {
    /// (name, source, the unnoted sites the rule must report)
    type Case = (&'static str, &'static str, Vec<(usize, Site)>);
    let cases: [Case; 9] = [
        ("noted block", "fn f() {\n    // SAFETY: p is live.\n    let x = unsafe { *p };\n}\n", vec![]),
        ("note above an enclosing macro call", "fn f() {\n    // SAFETY: read-only getter.\n    assert_eq!(\n        a,\n        unsafe { w.get() },\n    );\n}\n", vec![]),
        ("one note, two statements", "fn f() {\n    // SAFETY: both getters.\n    let a = unsafe { e.a() };\n    let b = unsafe { e.b() };\n}\n", vec![(4, Site::Block)]),
        ("note above another statement", "fn f() {\n    // SAFETY: for the call below.\n    let frame = make();\n    unsafe { call(frame) }\n}\n", vec![(4, Site::Block)]),
        ("SAFETY in a string", "fn f() {\n    let s = \"SAFETY: no\";\n    unsafe { g() }\n}\n", vec![(3, Site::Block)]),
        ("note after the block", "fn f() {\n    unsafe { g() } // SAFETY: too late\n}\n", vec![(2, Site::Block)]),
        ("free unsafe impl", "struct S;\nunsafe impl Send for S {}\n// SAFETY: S owns no thread-bound state.\nunsafe impl Sync for S {}\n", vec![(2, Site::Impl)]),
        ("class-macro impl", "define_class!(\n    #[unsafe(super(NSObject))]\n    struct T;\n    unsafe impl NSObjectProtocol for T {}\n);\n", vec![]),
        ("declarations are no sites", "pub unsafe fn f() {}\nunsafe extern \"C\" { fn g(); }\n#[unsafe(no_mangle)]\npub extern \"C\" fn h() {}\n", vec![]),
    ];
    let mut f = Vec::new();
    for (name, source, want) in cases {
        let got = unnoted_sites(source);
        if got != want {
            f.push(format!("{name}: unnoted {got:?}, want {want:?}"));
        }
    }
    assert!(f.is_empty(), "[census rule] {}", f.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=SAFETY × L1; kind=source-census; mechanism=openapp-widget's only `unsafe` blocks construct the accesskit adapter (`SubclassingAdapter::new`, or the `macos_from_ns_view` constructor that wraps it) — the plan's ruling by mechanism: the OPENAPP_AX_DEBUG_ACTIVATE poke (a raw `msg_send!` on the view) is gone
#[test]
fn openapp_widget_unsafe_only_constructs_the_accesskit_adapter() {
    let root = workspace();
    let mut files = Vec::new();
    rs_files(&root.join("crates/openapp-widget/src"), &mut files);
    let mut findings = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("openapp-widget source");
        let lexed = xtask::walk::lex(&source).expect("lexes");
        let code = lexed.code();
        for (at, site) in sites(code) {
            let body_end = match site {
                Site::Block => {
                    let open = at + code[at..].find('{').expect("a block opens");
                    let mut depth = 0usize;
                    let mut end = open;
                    for (i, b) in code.bytes().enumerate().skip(open) {
                        match b {
                            b'{' => depth += 1,
                            b'}' => {
                                depth -= 1;
                                if depth == 0 {
                                    end = i;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    end
                }
                Site::Impl => at,
            };
            let body = &code[at..body_end];
            if !(body.contains("SubclassingAdapter::new") || body.contains("macos_from_ns_view")) {
                let line = source.as_bytes()[..at]
                    .iter()
                    .filter(|b| **b == b'\n')
                    .count()
                    + 1;
                findings.push(format!(
                    "{}:{line}: an `unsafe` {} that does not construct the accesskit adapter",
                    file.strip_prefix(&root).unwrap_or(&file).display(),
                    if site == Site::Block { "block" } else { "impl" }
                ));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "openapp-widget keeps unsafe beyond the adapter construction:\n  {}",
        findings.join("\n  ")
    );
}
