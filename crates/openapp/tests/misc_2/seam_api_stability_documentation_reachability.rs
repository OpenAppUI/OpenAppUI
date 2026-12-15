//! Seam — Documentation reachability for every umbrella public symbol
//! (P1.10.8 H4).
//!
//! **Producer:** every `pub use openapp_X::Y` line in
//! `crates/openapp/src/lib.rs` and the `prelude` module.
//! **Consumer:** rustdoc — every umbrella public symbol must have
//! substantive documentation, not just a one-line stub.
//!
//! ## Strengthens `cargo doc -D warnings`
//!
//! `cargo doc -D warnings` (paired with the workspace's
//! `#![deny(missing_docs)]` per crate) checks that every public symbol
//! has *some* doc comment. It does NOT check that the comment is
//! substantive. A `/// .` one-line stub passes the missing-docs lint
//! but is unusable for any downstream user. This test asserts each
//! umbrella public symbol's rustdoc contains at least one of:
//!
//! - a code example (` ``` ` block — at least 3 backticks);
//! - a markdown link (`[name]` or `[name](url)`);
//! - 80+ characters of prose (a meaningful paragraph).
//!
//! ## Anti-pattern #14 (BINDING) regression target
//!
//! Per the P1.10.8 card spec H4: documentation reachability is a
//! phase-boundary contract. A documented public symbol that loses its
//! rustdoc body during a refactor is invisible to downstream users —
//! the symbol still resolves, the cargo doc build still passes, but
//! the user encounters an empty page. This test catches that gap
//! structurally.
//!
//! ## Implementation per card §"Scope discipline" H4 simpler version
//!
//! "If JSON docs aren't accessible cleanly, ship a simpler version:
//! parse `crates/openapp/src/lib.rs` for `pub use ...` items; for each,
//! the source rustdoc must exist (not empty stub)."
//!
//! This test:
//! 1. Walks `crates/openapp/src/lib.rs` and extracts every
//!    `pub use ITEM_PATH::{name, name, ...};` line.
//! 2. For each `name`, locates its definition in the workspace source
//!    (sub-crate path resolved from the use line).
//! 3. Reads the doc comment immediately preceding the definition.
//! 4. Asserts the doc body is substantive per the rule above.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Workspace root — derived from `CARGO_MANIFEST_DIR`. The test runs
/// from `crates/openapp/`; up two directories is the workspace root.
fn workspace_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .expect("CARGO_MANIFEST_DIR has at least two ancestors")
}

/// One umbrella public re-export.
#[derive(Debug, Clone)]
struct Reexport {
    /// Sub-crate name (e.g. `openapp_geo`).
    sub_crate: String,
    /// Item name as exposed at the umbrella (e.g. `Point`).
    name: String,
    /// Source line number in `lib.rs` (1-based) for diagnostics.
    line_in_lib_rs: usize,
}

/// Parse `crates/openapp/src/lib.rs` for every `pub use` item.
/// Handles single-name and brace-list forms; spans multiple physical
/// lines via brace-balance. Skips the `paint` sub-module and `prelude`
/// module (they re-export crate-internal items already covered by
/// their parent re-export).
fn parse_umbrella_reexports() -> Vec<Reexport> {
    let path = workspace_root().join("crates/openapp/src/lib.rs");
    let src = fs::read_to_string(&path).expect("read crates/openapp/src/lib.rs");
    let mut out = Vec::new();
    // Manual brace-aware scan: collect each `pub use ...;` statement.
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut line_no = 1usize;
    while i < bytes.len() {
        // Track newlines.
        if bytes[i] == b'\n' {
            line_no += 1;
            i += 1;
            continue;
        }
        // Find `pub use` at start of stmt (ignore inside doctest fences).
        if i + 7 < bytes.len() && &bytes[i..i + 7] == b"pub use" {
            // Make sure we're at a statement start (preceded by start
            // of line + optional whitespace).
            let mut p = i;
            while p > 0 && bytes[p - 1] != b'\n' {
                p -= 1;
            }
            let prefix = &src[p..i];
            if prefix.trim().is_empty() {
                // Find the terminating semicolon.
                let stmt_start = i;
                let mut j = i + 7;
                let mut depth: i32 = 0;
                while j < bytes.len() {
                    match bytes[j] {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        b';' if depth == 0 => break,
                        b'\n' => line_no += 1,
                        _ => {}
                    }
                    j += 1;
                }
                if j < bytes.len() {
                    let stmt = &src[stmt_start..j]; // excludes `;`
                    parse_stmt(stmt, line_no, &mut out);
                    i = j + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Parse a single `pub use openapp_X::{a, b, c}` or
/// `pub use openapp_X::a` statement.
///
/// Skips `pub use crate::*` statements — those re-export items the
/// umbrella ALREADY pulled in from a sub-crate via a prior
/// `pub use openapp_X::*` line; the substantive doc lives at the
/// sub-crate definition site, which the prior line covers. The
/// `prelude` module is the canonical case (it `pub use crate::{...}`s
/// the user-facing surface for glob convenience).
fn parse_stmt(stmt: &str, line_in_lib_rs: usize, out: &mut Vec<Reexport>) {
    // Strip leading `pub use`.
    let body = stmt.trim_start_matches("pub use").trim();
    // Skip intra-crate re-exports: `pub use crate::...`.
    if body.starts_with("crate::") || body == "crate" {
        return;
    }
    // Skip relative re-exports: `pub use self::...` / `pub use super::...`.
    if body.starts_with("self::") || body.starts_with("super::") {
        return;
    }
    // Two shapes:
    //   openapp_X::Item                    — single name
    //   openapp_X::{a, b, c, d}            — brace list
    if let Some(brace_start) = body.find('{') {
        let prefix = body[..brace_start].trim().trim_end_matches("::");
        let sub_crate = prefix.split("::").next().unwrap_or("").to_string();
        let brace_end = body.rfind('}').unwrap_or(body.len());
        let inner = &body[brace_start + 1..brace_end];
        for raw in inner.split(',') {
            let name = raw.trim();
            if name.is_empty() {
                continue;
            }
            // Strip `as Alias` if present (alias re-exports name to the
            // alias; the source name is what we doc-check).
            let source_name = name.split_whitespace().next().unwrap_or(name).to_string();
            // Skip `*` glob re-exports.
            if source_name == "*" {
                continue;
            }
            out.push(Reexport {
                sub_crate: sub_crate.clone(),
                name: source_name,
                line_in_lib_rs,
            });
        }
    } else {
        // Single-name re-export.
        let last = body.split("::").last().unwrap_or("").trim();
        let sub_crate = body.split("::").next().unwrap_or("").trim().to_string();
        if !last.is_empty() && last != "*" {
            out.push(Reexport {
                sub_crate,
                name: last.to_string(),
                line_in_lib_rs,
            });
        }
    }
}

/// Map `openapp_X` sub-crate name to its source-tree dir.
fn sub_crate_dir(workspace: &Path, sub: &str) -> Option<PathBuf> {
    // Convention: `openapp_geo` → `crates/openapp-geo/src`.
    // Hyphenize the suffix.
    let dirname = sub.replace('_', "-");
    let candidate = workspace.join("crates").join(&dirname).join("src");
    if candidate.is_dir() {
        Some(candidate)
    } else {
        None
    }
}

/// Read every `.rs` file under a directory recursively.
fn read_all_rs(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, String)>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        // Sorted: the first file that defines a name decides which doc comment is
        // checked, and `read_dir` order differs between file systems.
        let mut paths: Vec<PathBuf> = rd.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for p in paths {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
                if let Ok(s) = fs::read_to_string(&p) {
                    out.push((p, s));
                }
            }
        }
    }
    walk(root, &mut out);
    out
}

/// Search a source file for the **top-level** (column-0) definition
/// of `name` and return the preceding doc-comment block, if found.
///
/// Top-level only — this rejects `impl` block methods of the same
/// name (e.g. `TextAreaHandle::text` shadowing the free fn `text`).
/// Free-function constructors at the umbrella surface are always
/// top-level in their source files; if a future maker moves one
/// inside an impl, the test will fail until they hoist it back out
/// or extend the parser.
fn find_doc_comment(src: &str, name: &str) -> Option<String> {
    // Definition shapes: `pub struct NAME`, `pub enum NAME`, `pub fn NAME`,
    // `pub trait NAME`, `pub type NAME`, `pub const NAME`,
    // `pub static NAME`. Search per-line in the comment-blanked view; on
    // match, read the item's outer doc through the one lexer.
    //
    // `pub mod NAME;` is intentionally NOT a candidate. The umbrella
    // re-exports items (struct / fn / trait / type / const), never
    // sub-crate modules — and `pub mod find_bar;` in widgets/lib.rs
    // would otherwise shadow the `pub fn find_bar()` definition that
    // the umbrella's `pub use openapp_widgets::find_bar` actually
    // resolves to.
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(src.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let candidates: &[&str] = &[
        "pub struct ",
        "pub enum ",
        "pub fn ",
        "pub trait ",
        "pub type ",
        "pub const ",
        "pub static ",
        "pub unsafe fn ",
        "pub async fn ",
        "pub(crate) struct ", // not user-visible but defensive
    ];
    for (i, line) in lines.iter().enumerate() {
        // Reject indented matches — top-level only.
        if line.starts_with([' ', '\t']) {
            continue;
        }
        let trimmed = line.trim_start();
        for prefix in candidates {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                // Match `NAME` exactly (followed by space, `<`, `(`,
                // `:`, `=`, `;`, `{`).
                let after_name = rest.strip_prefix(name);
                if let Some(after) = after_name {
                    let next = after.chars().next().unwrap_or(' ');
                    if next.is_whitespace()
                        || next == '<'
                        || next == '('
                        || next == ':'
                        || next == '='
                        || next == ';'
                        || next == '{'
                    {
                        // The doc block rustdoc renders: the one lexer's
                        // `doc_before` passes over attributes, blank lines and
                        // plain `//` notes between the `///` block and the item.
                        let docs: Vec<String> = lexed
                            .doc_before(starts[i])
                            .iter()
                            .map(|c| c.text.trim_start().to_string())
                            .collect();
                        return Some(docs.join("\n"));
                    }
                }
            }
        }
    }
    None
}

/// Substantive-doc rule: at least one of (1) a fenced code block
/// (` ``` `), (2) a `[link]` markdown reference, (3) 80+ characters
/// of prose.
fn is_substantive(doc: &str) -> bool {
    if doc.contains("```") {
        return true;
    }
    if doc.contains('[') && doc.contains(']') {
        return true;
    }
    // Strip code-fence and link tokens; count remaining prose chars.
    let prose_len: usize = doc.chars().filter(|c| !c.is_whitespace()).count();
    prose_len >= 80
}

/// Items intentionally exempt from the substantive-doc rule. These
/// are typically simple-enum variants whose name + return type already
/// describe the meaning, or __test-support shims marked `#[doc(hidden)]`
/// (which the rustdoc tooling drops anyway). Each entry MUST cite the
/// rationale; bare names without justification fail review.
const SUBSTANTIVE_DOC_EXEMPTIONS: &[(&str, &str)] = &[
    // Format: ("ItemName", "rationale").
    //
    // Currently empty — every umbrella-public item has a substantive
    // doc body in the post-`phase-1.9-shipped` baseline. This list
    // exists for future maker use: if a one-liner is genuinely the
    // right doc shape (e.g. an obvious enum variant), add the entry +
    // rationale here, do NOT delete the assertion.
];

#[test]
fn seam_api_stability_documentation_reachability() {
    let workspace = workspace_root();
    let reexports = parse_umbrella_reexports();
    assert!(
        !reexports.is_empty(),
        "parser found no `pub use` items in crates/openapp/src/lib.rs — \
         the lib file shape regressed; this assertion fails BEFORE any \
         doc check could mask the parser bug"
    );

    // Group by sub_crate; load each sub-crate's source files once.
    let mut sources_by_crate: BTreeMap<String, Vec<(PathBuf, String)>> = BTreeMap::new();
    for r in &reexports {
        if !sources_by_crate.contains_key(&r.sub_crate) {
            if let Some(dir) = sub_crate_dir(&workspace, &r.sub_crate) {
                let files = read_all_rs(&dir);
                sources_by_crate.insert(r.sub_crate.clone(), files);
            }
        }
    }

    let exempt_names: std::collections::HashSet<&str> =
        SUBSTANTIVE_DOC_EXEMPTIONS.iter().map(|(n, _)| *n).collect();
    let mut violations: Vec<String> = Vec::new();
    let mut not_found: Vec<String> = Vec::new();
    let mut checked: usize = 0;

    for r in &reexports {
        // Free-function constructors look like `text_field` /
        // `find_bar` / `column` etc.; they ARE checked. Skip
        // exemptions explicitly.
        if exempt_names.contains(r.name.as_str()) {
            continue;
        }
        let Some(files) = sources_by_crate.get(&r.sub_crate) else {
            not_found.push(format!(
                "{}::{} — sub-crate dir not found (umbrella line {})",
                r.sub_crate, r.name, r.line_in_lib_rs
            ));
            continue;
        };
        let mut found_doc: Option<String> = None;
        for (_p, src) in files {
            if let Some(doc) = find_doc_comment(src, &r.name) {
                found_doc = Some(doc);
                break;
            }
        }
        match found_doc {
            None => {
                not_found.push(format!(
                    "{}::{} — definition not located in {} (umbrella line {})",
                    r.sub_crate, r.name, r.sub_crate, r.line_in_lib_rs
                ));
            }
            Some(doc) => {
                checked += 1;
                if !is_substantive(&doc) {
                    violations.push(format!(
                        "{}::{} — doc body not substantive (lacks code \
                         example / markdown link / ≥80 prose chars). \
                         Doc was: {:?} (umbrella line {})",
                        r.sub_crate, r.name, doc, r.line_in_lib_rs
                    ));
                }
            }
        }
    }

    // Diagnostic gates: report parser-side gaps separately so a
    // future-maker reading the failure can distinguish "doc rotted"
    // from "test parser missed a definition shape." Parser gaps are
    // soft-fail (warn) until 100% coverage; doc gaps are HARD fail
    // because they're the load-bearing contract.
    if !not_found.is_empty() && not_found.len() > reexports.len() / 4 {
        // > 25% miss rate suggests parser regression; fail hard so a
        // future maker fixes the parser before the doc check silently
        // skips items.
        panic!(
            "documentation-reachability parser miss rate too high \
             ({}/{} items not located): {:#?}",
            not_found.len(),
            reexports.len(),
            not_found
        );
    }

    assert!(
        violations.is_empty(),
        "documentation reachability violations ({}/{} items checked, \
         {} parser misses tolerated): {:#?}",
        violations.len(),
        checked,
        not_found.len(),
        violations
    );
    assert!(
        checked > 30,
        "documentation reachability: only {} items checked — expected \
         > 30 (umbrella public surface is broader); parser likely \
         regressed",
        checked
    );
}

#[test]
fn seam_api_stability_documentation_reachability_parser_smoke() {
    // Smoke test the parser before the main assertion runs. This
    // helps a future maker debug parser regressions independently
    // from doc-content regressions.
    let reexports = parse_umbrella_reexports();
    // Spot-check: known names that MUST be present.
    let names: Vec<&str> = reexports.iter().map(|r| r.name.as_str()).collect();
    for required in &[
        "App",
        "WidgetId",
        "WindowId",
        "Point",
        "Size",
        "Rect",
        "Insets",
        "Signal",
        "SignalScope",
        "EffectHandle",
        "Style",
        "Widget",
        "MaybeSignal",
        "EditHistory",
        "Findable",
        "Caret",
        "LaidOutParagraph",
    ] {
        assert!(
            names.contains(required),
            "umbrella reachability parser missed `{}` — parser \
             regression. All names found: {:?}",
            required,
            names
        );
    }
}

#[test]
fn seam_api_stability_substantive_doc_rule_is_self_consistent() {
    // The rule itself MUST treat the test's own exemplar inputs
    // consistently. If a future maker tightens / loosens the rule and
    // the existing umbrella docs no longer satisfy it, this is the
    // first place the regression surfaces.
    assert!(is_substantive(
        "Just a sentence with at least eighty characters of prose, \
         which is the third option in the substantive-doc rule \
         specification."
    ));
    assert!(is_substantive("Has a [link] reference."));
    assert!(is_substantive(
        "Has a code example.\n\n```rust\nfn x() {}\n```\n"
    ));
    assert!(!is_substantive("."));
    assert!(!is_substantive("short."));
}
