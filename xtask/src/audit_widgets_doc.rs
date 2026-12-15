//! `cargo xtask audit-widgets-doc`: w5-114 type and signature audit.
//!
//! Numbered widget sections and explicit impl blocks declare an owning type.
//! The AST index follows module/type identities, aliases and public re-exports;
//! a sibling's method or an unadopted trait default cannot supply a missing API.
//! Free shorthands resolve through their public export, not a global name bag.
//! Compare receiver presence, ordinary argument count and callable input types
//! for Fn/FnMut/FnOnce (including bounded generic callbacks). Ordinary argument
//! types and return types are outside this pass's signature comparison.
//!
//! General convention recipes without an explicit impl are not widget-owned
//! declarations. Future/retired sections and historical subsections retain
//! their existing exclusions. Generative macros and unresolved glob exports
//! receive no global-name fallback; this is a syntactic audit, not rustc.
//! Concrete findings remain visible as ERROR or an explicitly tracked NOTE.
//! New waivers pin the exact diagnostic as well as section and method, so a
//! changed owner/signature is new drift. Exit 0: no errors; 1: drift; 2: tool error.

#[path = "audit_widgets_doc_resolver.rs"]
mod resolver;

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

// ─── Constants ─────────────────────────────────────────────────────

/// Widget-backing crate `src/` roots the resolution set is drawn from.
/// Every `pub fn` declared under these directories is a valid resolution
/// target. See the module rustdoc § "Resolution scope".
pub const WIDGET_CRATE_SRC_DIRS: &[&str] = &[
    "crates/openapp-widgets/src",
    "crates/openapp-widget/src",
    "crates/openapp-platform/src",
    "crates/openapp-platform-services/src",
    "crates/openapp-style/src",
    "crates/openapp-scene/src",
    // Heat 2 / U6-1: the civil date family the pickers bind (`CalendarDate`,
    // `Time`, `DateTime`) is defined here and re-exported by openapp-widgets.
    "crates/openapp-civil/src",
];

/// The style-vocabulary TRAITS whose method names join the resolution set.
///
/// `Styled` (PROPERTIES axis, `crates/openapp-widget/src/styled.rs`) and
/// `Styleable` (STATES axis, `crates/openapp-style/src/style_slots.rs`) author
/// the builder vocabulary ONCE as trait defaults; an adopting widget writes
/// only the two accessors. Their methods carry no `pub`, so the `pub fn` arm
/// cannot see them — [`collect_style_trait_fns`] scans these trait bodies
/// instead. See the module rustdoc § "Trait-method resolution".
pub const STYLE_TRAIT_NAMES: &[&str] = &["Styled", "Styleable"];

/// Workspace-relative path to the audited documentation file.
pub const WIDGETS_DOC_PATH: &str = "docs/WIDGETS.md";

/// Default waiver-file name at the workspace root.
pub const DEFAULT_WAIVER_FILE: &str = ".audit-widgets-doc-waivers.toml";

// ─── Schema types ──────────────────────────────────────────────────

/// A `pub fn NAME` parsed from a ```rust``` block in the doc, with the
/// enclosing `##` section heading and 1-based source line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocFn {
    /// The enclosing `##` section heading text, e.g. `"10. TextField"`.
    pub section: String,
    /// The parsed function name, e.g. `"text_field"`.
    pub method: String,
    /// 1-based line number of the `pub fn` line in `docs/WIDGETS.md`.
    pub line_number: usize,
}

/// A single audit finding: a documented `pub fn` that did NOT resolve in the
/// widget-crate sources. `level` is `Error` unless a waiver downgraded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The enclosing `##` section heading.
    pub section: String,
    /// The unresolved function name.
    pub method: String,
    /// 1-based line number in `docs/WIDGETS.md`.
    pub line_number: usize,
    /// `ERROR` (fails exit) or `NOTE` (waivered).
    pub level: Level,
    /// Exact owner/signature diagnostic, also used by narrowly scoped waivers.
    pub detail: String,
}

impl Finding {
    /// Format in the canonical xtask audit shape:
    /// ``docs/WIDGETS.md:LINE: <level>: unresolved-doc-fn: `pub fn <name>` in
    /// §<section> resolves in no widget-crate source``.
    pub fn format(&self) -> String {
        format!(
            "{}:{}: {}: unresolved-doc-fn: `pub fn {}` documented under §{} does not match its exported owner/signature: {}",
            WIDGETS_DOC_PATH,
            self.line_number,
            self.level.as_str(),
            self.method,
            self.section,
            self.detail,
        )
    }
}

/// Finding severity after waiver application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Fails the exit code.
    Error,
    /// Informational (waivered).
    Note,
}

impl Level {
    /// `ERROR` / `NOTE`.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Note => "NOTE",
        }
    }
}

/// Parsed `.audit-widgets-doc-waivers.toml`. Top-level table is `waivers` —
/// an array of records each scoping a single `(section, method)` pair.
#[derive(Debug, Default, Clone)]
pub struct WaiverFile {
    /// All waiver entries in declaration order.
    pub waivers: Vec<Waiver>,
}

/// A single waiver entry. Matches a finding when BOTH `section` and `method`
/// equal the finding's — so a waiver covers exactly one documented phantom,
/// and NEW drift in an already-waivered section is still caught.
#[derive(Debug, Clone)]
pub struct Waiver {
    /// The `##` section heading the phantom lives under, e.g. `"28. List / VirtualList"`.
    pub section: String,
    /// The phantom method name, e.g. `"item_builder"`.
    pub method: String,
    /// Free-form rationale (printed as part of the NOTE output).
    pub reason: String,
    /// Tracking carrier that will resolve the deferred reconcile.
    pub carrier: String,
    /// Optional exact reviewed diagnostic; new owner/signature drift is uncovered.
    pub detail: Option<String>,
}

// ─── Public entry point ────────────────────────────────────────────

/// Run the audit. Returns the process exit code: `0` if no ERROR findings,
/// `1` if at least one ERROR finding, `2` on tool error.
///
/// `args`: CLI tokens after the subcommand. Supports `--waiver-file PATH`,
/// `--doc PATH` (override the audited markdown — for tests), `-h` / `--help`.
pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return 0;
    }
    let waiver_override = parse_flag_value(args, "--waiver-file");
    let doc_override = parse_flag_value(args, "--doc");

    let root = resolve_workspace_root();
    eprintln!("[audit-widgets-doc] workspace root: {}", root.display());

    let doc_path = match &doc_override {
        Some(p) => p.clone(),
        None => root.join(WIDGETS_DOC_PATH),
    };
    let markdown = match fs::read_to_string(&doc_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "[audit-widgets-doc] failed to read {}: {e}",
                doc_path.display()
            );
            return 2;
        }
    };

    let waivers = match load_waivers(&root, waiver_override.as_deref()) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[audit-widgets-doc] failed to load waivers: {e}");
            return 2;
        }
    };
    eprintln!(
        "[audit-widgets-doc] waivers loaded: {} entries",
        waivers.waivers.len()
    );

    let findings = match collect_findings(&root, &markdown, &waivers) {
        Ok(findings) => findings,
        Err(e) => {
            eprintln!("[audit-widgets-doc] failed to index declarations: {e}");
            return 2;
        }
    };

    let errors = findings.iter().filter(|f| f.level == Level::Error).count();
    let notes = findings.iter().filter(|f| f.level == Level::Note).count();

    if findings.is_empty() {
        eprintln!("[audit-widgets-doc] PASS — every documented `pub fn` resolves");
        return 0;
    }
    eprintln!("[audit-widgets-doc] findings (ERROR={errors}, NOTE={notes}):");
    for f in &findings {
        eprintln!("  {}", f.format());
    }
    if errors > 0 {
        eprintln!(
            "[audit-widgets-doc] FAIL — {errors} unresolved documented `pub fn` (NEW drift). \
             Fix the doc to match the shipped surface, or (for a legitimate pending reconcile) \
             add a waiver to {DEFAULT_WAIVER_FILE}."
        );
        1
    } else {
        eprintln!("[audit-widgets-doc] PASS — all {notes} finding(s) waivered as NOTE");
        0
    }
}

fn print_help() {
    eprintln!(
        "usage: cargo xtask audit-widgets-doc [--waiver-file PATH] [--doc PATH]\n\
         \n\
         WIDGETS.md drift auditor (CARD 6). Asserts every `pub fn NAME` written\n\
         inside a ```rust``` block in docs/WIDGETS.md resolves to a `pub fn NAME`\n\
         in the widget-crate sources:\n\
         \n\
           crates/openapp-widgets/src\n\
           crates/openapp-widget/src\n\
           crates/openapp-platform/src\n\
           crates/openapp-platform-services/src\n\
           crates/openapp-style/src\n\
           crates/openapp-scene/src\n\
         \n\
         Exemptions: sections whose heading carries a `(v0.N)` tag or `RETIRED`,\n\
         and `### ...HISTORICAL...` / `### ...not implemented...` subsections.\n\
         \n\
         Resolution follows the documented type and public export path.\n\
         Compare receiver, argument count and callable input types; trait\n\
         defaults apply only to actual adopters. Return and ordinary argument\n\
         types are outside this syntactic pass. New waivers may pin `detail`.\n\
         \n\
         Flags:\n\
           --waiver-file PATH  Override the default waiver file\n\
                               (.audit-widgets-doc-waivers.toml at workspace root).\n\
           --doc PATH          Override the audited markdown (default docs/WIDGETS.md).\n\
           -h, --help          Show this message.\n\
         \n\
         Waiver schema (one `(section, method)` pair per entry):\n\
         \n\
           [[waivers]]\n\
           section = \"28. List / VirtualList\"\n\
           method  = \"item_builder\"\n\
           reason  = \"why this drift is a tracked pending reconcile\"\n\
           carrier = \"v0.2-widgets-doc-reconcile-...\"\n\
         \n\
         Exit codes:\n\
           0 — no ERROR findings (NOTE allowed)\n\
           1 — at least one ERROR finding (NEW drift)\n\
           2 — tool error (filesystem / parse)"
    );
}

/// Read `--flag VALUE` or `--flag=VALUE` out of `args`.
fn parse_flag_value(args: &[String], flag: &str) -> Option<PathBuf> {
    let eq_prefix = format!("{flag}=");
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        if a == flag {
            if let Some(v) = iter.next() {
                return Some(PathBuf::from(v));
            }
        } else if let Some(v) = a.strip_prefix(&eq_prefix) {
            return Some(PathBuf::from(v));
        }
    }
    None
}

/// Audit owned document claims and retain exact diagnostics for callers.
/// Used by the CLI and its real-document detector controls.
pub fn collect_findings(
    root: &Path,
    markdown: &str,
    waivers: &WaiverFile,
) -> io::Result<Vec<Finding>> {
    let resolution = resolver::Index::collect(root)?;
    let doc_fns: Vec<_> = parse_doc_fns(markdown)
        .into_iter()
        .filter(|d| resolver::is_catalog_claim(d, markdown))
        .collect();
    let mut findings: Vec<Finding> = Vec::new();
    for d in &doc_fns {
        let detail = match resolution.resolve(d, markdown) {
            Ok(()) => continue,
            Err(reason) => reason,
        };
        let level = if waivers.waivers.iter().any(|w| {
            w.section == d.section
                && w.method == d.method
                && w.detail.as_ref().is_none_or(|expected| expected == &detail)
        }) {
            Level::Note
        } else {
            Level::Error
        };
        findings.push(Finding {
            section: d.section.clone(),
            method: d.method.clone(),
            line_number: d.line_number,
            level,
            detail,
        });
    }

    Ok(findings)
}

// ─── Doc parser ────────────────────────────────────────────────────

/// Parse every `pub fn NAME` inside a ```rust``` fenced block of `markdown`,
/// tracking the enclosing `##` section + `###` subsection so exempt sections
/// and HISTORICAL/not-implemented subsections are skipped.
///
/// Fence handling mirrors the whole audit family's line scanner: a line
/// starting with ```` ``` ```` toggles the fence; the block is "rust" only
/// when the opening fence's info string starts with `rust` (so ```` ```rust ````
/// / ```` ```rust,no_run ```` count, but ```` ```toml ```` / ```` ```text ````
/// do not).
pub fn parse_doc_fns(markdown: &str) -> Vec<DocFn> {
    let mut out = Vec::new();
    let mut section = String::new();
    let mut subheading = String::new();
    let mut section_exempt = false;
    let mut in_rust = false;

    for (idx, raw) in markdown.lines().enumerate() {
        let line_number = idx + 1;

        // Fence toggles first — a ```rust line is never a heading.
        if raw.trim_start().starts_with("```") {
            if in_rust {
                in_rust = false;
            } else {
                let info = raw.trim_start().trim_start_matches('`');
                in_rust = info.trim_start().starts_with("rust");
            }
            continue;
        }

        if !in_rust {
            if let Some(h) = raw.strip_prefix("## ") {
                section = h.trim().to_string();
                subheading = String::new();
                section_exempt = is_section_exempt(&section);
            } else if let Some(sh) = raw.strip_prefix("### ") {
                subheading = sh.trim().to_string();
            }
            continue;
        }

        // Inside a ```rust``` block.
        if section_exempt || is_historical_subheading(&subheading) {
            continue;
        }
        if let Some(name) = extract_pub_fn_name(raw) {
            out.push(DocFn {
                section: section.clone(),
                method: name.to_string(),
                line_number,
            });
        }
    }
    out
}

/// Extract the function name from a `pub fn NAME...` declaration line, or
/// `None` if the line is not a `pub fn` declaration.
///
/// Handles a leading `pub(crate)` / `pub(super)` visibility qualifier and the
/// `async` / `const` / `unsafe` / `extern "abi"` fn modifiers, and strips the
/// generic / argument list that follows the name. A non-`pub` line, a `pub`
/// non-fn item (`pub struct` / `pub const NAME`), or a `.method()` call line
/// returns `None`.
pub fn extract_pub_fn_name(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let mut rest = t.strip_prefix("pub")?;
    // The char after `pub` must be whitespace or `(` — reject `pubfoo`.
    if !(rest.starts_with(char::is_whitespace) || rest.starts_with('(')) {
        return None;
    }
    rest = rest.trim_start();
    // Optional `(crate)` / `(super)` / `(in path)` visibility qualifier.
    if rest.starts_with('(') {
        let close = rest.find(')')?;
        rest = rest[close + 1..].trim_start();
    }
    // Skip fn modifiers in any order.
    loop {
        let before = rest;
        for kw in ["async", "const", "unsafe"] {
            if let Some(r) = rest.strip_prefix(kw) {
                if r.starts_with(char::is_whitespace) {
                    rest = r.trim_start();
                }
            }
        }
        if let Some(r) = rest.strip_prefix("extern") {
            if r.starts_with(char::is_whitespace) || r.starts_with('"') {
                rest = r.trim_start();
                if let Some(after_quote) = rest.strip_prefix('"') {
                    if let Some(q) = after_quote.find('"') {
                        rest = after_quote[q + 1..].trim_start();
                    }
                }
            }
        }
        if rest == before {
            break;
        }
    }
    // Now expect `fn <name>`.
    let after_fn = rest.strip_prefix("fn")?;
    if !after_fn.starts_with(char::is_whitespace) {
        return None;
    }
    let after_fn = after_fn.trim_start();
    let end = after_fn
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(after_fn.len());
    if end == 0 {
        return None;
    }
    let name = &after_fn[..end];
    let first = name.chars().next()?;
    if !(first.is_alphabetic() || first == '_') {
        return None;
    }
    Some(name)
}

/// A section is exempt when its `##` heading carries a `(v0.2)`…`(v0.9)`
/// version tag (a future widget whose documented API is a plan) or the word
/// `RETIRED` (a tombstone). See the module rustdoc § "Exemptions".
pub fn is_section_exempt(heading: &str) -> bool {
    if heading.contains("RETIRED") {
        return true;
    }
    for n in 2..=9 {
        if heading.contains(&format!("(v0.{n})")) {
            return true;
        }
    }
    false
}

/// A `###` subsection is exempt when its heading contains `HISTORICAL` or
/// `not implemented` (case-insensitive) — an explicitly-labelled tombstone
/// code block.
pub fn is_historical_subheading(sub: &str) -> bool {
    let lower = sub.to_lowercase();
    lower.contains("historical") || lower.contains("not implemented")
}

// ─── Resolution set ────────────────────────────────────────────────

/// Collect every `pub fn NAME` declared under the [`WIDGET_CRATE_SRC_DIRS`]
/// roots into a name set — the resolution target for documented `pub fn`s.
pub fn collect_widget_pub_fns(workspace_root: &Path) -> io::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for dir in WIDGET_CRATE_SRC_DIRS {
        let abs = workspace_root.join(dir);
        let mut files = Vec::new();
        collect_rs_files(&abs, &mut files)?;
        for f in &files {
            let source = crate::walk::read_source(f)?;
            for line in source.code().lines() {
                if let Some(name) = extract_pub_fn_name(line) {
                    names.insert(name.to_string());
                }
            }
        }
    }
    Ok(names)
}

/// Collect the method names declared by the [`STYLE_TRAIT_NAMES`] traits into
/// a name set — the second half of the resolution target.
///
/// The style vocabulary is authored ONCE as trait defaults (`Styled` /
/// `Styleable`), so an adopting widget's `.font_weight(..)` / `.hover_style(..)`
/// builder has NO `pub fn` declaration anywhere: a trait method carries no
/// visibility qualifier. Scanning for `pub fn` alone therefore mis-reports every
/// documented trait builder as drift. This scans the same
/// [`WIDGET_CRATE_SRC_DIRS`] roots for a `pub trait <NAME>` header whose name is
/// in [`STYLE_TRAIT_NAMES`], then collects every `fn NAME` declared at brace
/// depth 1 of that trait body (the method headers — a default body's inner
/// items sit deeper and are skipped).
///
/// Like the `pub fn` arm this is NAME-based: it does not verify that the widget
/// a method is documented under actually `impl`s the trait. See the module
/// rustdoc § "Known blind spot".
pub fn collect_style_trait_fns(workspace_root: &Path) -> io::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for dir in WIDGET_CRATE_SRC_DIRS {
        let abs = workspace_root.join(dir);
        let mut files = Vec::new();
        collect_rs_files(&abs, &mut files)?;
        for f in &files {
            let source = fs::read_to_string(f)?;
            names.extend(scan_style_trait_fns(&source));
        }
    }
    Ok(names)
}

/// Extract every style-trait method name from one Rust source text.
///
/// Split out of [`collect_style_trait_fns`] so the scan is unit-testable
/// without touching the filesystem.
pub fn scan_style_trait_fns(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut depth: i32 = 0;
    let mut in_trait = false;
    let lexical = crate::walk::lex(source).expect("style-trait source must lex");
    for raw in lexical.code().lines() {
        let trimmed = raw.trim_start();
        if !in_trait {
            if let Some(name) = style_trait_header(trimmed) {
                debug_assert!(STYLE_TRAIT_NAMES.contains(&name));
                in_trait = true;
                depth = 0;
            }
        }
        if !in_trait {
            continue;
        }
        // At brace depth 1 (inside the trait body, outside any method body)
        // a `fn NAME` line is a method header.
        if depth == 1 {
            if let Some(name) = extract_trait_fn_name(trimmed) {
                names.insert(name.to_string());
            }
        }
        depth += raw.bytes().filter(|byte| *byte == b'{').count() as i32
            - raw.bytes().filter(|byte| *byte == b'}').count() as i32;
        if depth <= 0 {
            in_trait = false;
        }
    }
    names
}

/// `Some(trait_name)` when `line` opens a `pub trait <NAME>` declaration whose
/// name is in [`STYLE_TRAIT_NAMES`], else `None`.
fn style_trait_header(line: &str) -> Option<&'static str> {
    let rest = line.strip_prefix("pub ")?.trim_start();
    let rest = rest.strip_prefix("trait")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let name = &rest[..end];
    STYLE_TRAIT_NAMES.iter().copied().find(|t| *t == name)
}

/// Extract the method name from a bare `fn NAME...` trait-method header, or
/// `None` if the line is not one. Mirrors [`extract_pub_fn_name`]'s tail
/// (modifiers + name scan) without the `pub` requirement.
fn extract_trait_fn_name(line: &str) -> Option<&str> {
    let mut rest = line;
    // A trait method may carry `async` / `const` / `unsafe`.
    loop {
        let before = rest;
        for kw in ["async", "const", "unsafe"] {
            if let Some(r) = rest.strip_prefix(kw) {
                if r.starts_with(char::is_whitespace) {
                    rest = r.trim_start();
                }
            }
        }
        if rest == before {
            break;
        }
    }
    let after_fn = rest.strip_prefix("fn")?;
    if !after_fn.starts_with(char::is_whitespace) {
        return None;
    }
    let after_fn = after_fn.trim_start();
    let end = after_fn
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(after_fn.len());
    if end == 0 {
        return None;
    }
    let name = &after_fn[..end];
    let first = name.chars().next()?;
    if !(first.is_alphabetic() || first == '_') {
        return None;
    }
    Some(name)
}

// Net brace delta of one source line, ignoring `//` line comments and the
// braces inside `'{'` / `"{"` literals the trait bodies actually contain.

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    crate::roster::collect_rs_files(dir, out)
}

// ─── Waivers ───────────────────────────────────────────────────────

/// Load the waiver file, or an empty set if the default path is absent.
/// Returns `Err` only on real I/O / parse errors — a missing default file is
/// NOT an error (the audit is still meaningful with zero waivers).
pub fn load_waivers(workspace_root: &Path, override_path: Option<&Path>) -> io::Result<WaiverFile> {
    let path = match override_path {
        Some(p) => p.to_path_buf(),
        None => workspace_root.join(DEFAULT_WAIVER_FILE),
    };
    if !path.exists() {
        return Ok(WaiverFile::default());
    }
    let text = fs::read_to_string(&path)?;
    parse_waiver_text(&text).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("failed to parse {}: {e}", path.display()),
        )
    })
}

/// Parse the TOML body of a waiver file. Public for unit-test access.
pub fn parse_waiver_text(text: &str) -> Result<WaiverFile, String> {
    let table: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut out = WaiverFile::default();
    let Some(waivers) = table.get("waivers") else {
        return Ok(out);
    };
    let Some(arr) = waivers.as_array() else {
        return Err("`waivers` must be an array of tables".into());
    };
    for (i, item) in arr.iter().enumerate() {
        let Some(t) = item.as_table() else {
            return Err(format!("waivers[{i}] must be a table"));
        };
        let get = |key: &str| -> Result<String, String> {
            t.get(key)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| format!("waivers[{i}].{key} missing or not a string"))
        };
        out.waivers.push(Waiver {
            section: get("section")?,
            method: get("method")?,
            reason: get("reason")?,
            carrier: get("carrier")?,
            detail: t
                .get("detail")
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| format!("waivers[{i}].detail must be a string"))
                })
                .transpose()?,
        });
    }
    Ok(out)
}

/// A waiver matches a finding when BOTH `section` and `method` equal the
/// finding's — so a waiver covers exactly one documented phantom and NEW
/// drift in an already-waivered section is still caught.
pub fn matches_waiver(section: &str, method: &str, waivers: &WaiverFile) -> bool {
    waivers
        .waivers
        .iter()
        .any(|w| w.section == section && w.method == method)
}

// ─── Workspace root ────────────────────────────────────────────────

/// Resolve the workspace root from `CARGO_MANIFEST_DIR`, walking parents until
/// a directory containing both `Cargo.toml` and `xtask/` is found. Mirrors
/// [`crate::audit_anti_vapor::resolve_workspace_root`].
pub fn resolve_workspace_root() -> PathBuf {
    crate::walk::resolve_workspace_root()
}

// ─── Unit tests ────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // SEAM-TEST-TAXONOMY: cell=CARD6 × L8; kind=mechanism-witness; mechanism=extract_pub_fn_name parses a generic free-fn / builder-method name and rejects non-fn lines
    #[test]
    fn extract_pub_fn_name_variants() {
        assert_eq!(
            extract_pub_fn_name(
                "pub fn text_field<M: TextModel + 'static>(model: M) -> TextFieldBuilder<M>;"
            ),
            Some("text_field")
        );
        assert_eq!(
            extract_pub_fn_name("    pub fn soft_wrap(self, enable: bool) -> Self;"),
            Some("soft_wrap")
        );
        assert_eq!(
            extract_pub_fn_name("pub(crate) const unsafe fn wild(x: u8) -> u8 {"),
            Some("wild")
        );
        // Non-fn lines.
        assert_eq!(
            extract_pub_fn_name("pub struct TextField { /* ... */ }"),
            None
        );
        assert_eq!(extract_pub_fn_name("pub const MAX: usize = 8;"), None);
        assert_eq!(
            extract_pub_fn_name("    .placeholder(\"Enter your name\")"),
            None
        );
        assert_eq!(extract_pub_fn_name("fn private_thing() {}"), None);
    }

    // SEAM-TEST-TAXONOMY: cell=CARD6 × L8; kind=mechanism-witness; mechanism=parse_doc_fns extracts pub fns from rust blocks + attributes the section
    #[test]
    fn parse_doc_fns_extracts_from_rust_block() {
        let md = "\
## 10. TextField

```rust
pub fn text_field(model: M) -> TextFieldBuilder<M>;
impl TextFieldBuilder<M> {
    pub fn placeholder(self, text: impl Into<String>) -> Self;
}
```
";
        let fns = parse_doc_fns(md);
        let names: Vec<&str> = fns.iter().map(|d| d.method.as_str()).collect();
        assert_eq!(names, vec!["text_field", "placeholder"]);
        assert!(fns.iter().all(|d| d.section == "10. TextField"));
    }

    // SEAM-TEST-TAXONOMY: cell=CARD6 × L8; kind=mechanism-witness; mechanism=parse_doc_fns ignores pub fns inside a ```toml / non-rust fence
    #[test]
    fn parse_doc_fns_ignores_non_rust_fence() {
        let md = "\
## 12. Thing

```toml
pub fn not_code_at_all(x: u8) -> u8;
```
";
        assert!(parse_doc_fns(md).is_empty());
    }

    // SEAM-TEST-TAXONOMY: cell=CARD6 × L8; kind=mechanism-witness; mechanism=parse_doc_fns skips (v0.N)/RETIRED sections + HISTORICAL subsections
    #[test]
    fn parse_doc_fns_skips_exempt_sections() {
        let md = "\
## 46. PrintPreview<D> (v0.2)

```rust
pub fn future_only(self) -> Self;
```

## 3. IconButton — RETIRED (folded into Button)

```rust
pub fn retired_only(self) -> Self;
```

## 5. Live

### Public API (HISTORICAL — not implemented)

```rust
pub fn tombstone(self) -> Self;
```

### Public API

```rust
pub fn real_one(self) -> Self;
```
";
        let names: Vec<String> = parse_doc_fns(md).into_iter().map(|d| d.method).collect();
        // Only the non-exempt, non-historical block survives.
        assert_eq!(names, vec!["real_one".to_string()]);
    }

    // SEAM-TEST-TAXONOMY: cell=CARD6 × L8; kind=mechanism-witness; mechanism=is_section_exempt fires on (v0.N)/RETIRED but NOT on "(macOS v0.1; Windows v0.2)"
    #[test]
    fn section_exemption_discriminates() {
        assert!(is_section_exempt("46. PrintPreview<D> (v0.2)"));
        assert!(is_section_exempt("48. InfiniteScroll<T> (v0.2)"));
        assert!(is_section_exempt(
            "3. IconButton — RETIRED (folded into Button)"
        ));
        // §44 StatusItem: "v0.2" appears but not the parenthesized `(v0.2)` tag.
        assert!(!is_section_exempt(
            "44. StatusItem (macOS v0.1; Windows v0.2)"
        ));
        assert!(!is_section_exempt("10. TextField"));
    }

    // SEAM-TEST-TAXONOMY: cell=CARD6 × L8; kind=mechanism-witness; mechanism=matches_waiver keys on (section, method) BOTH — new drift in a waivered section is NOT covered
    #[test]
    fn matches_waiver_is_section_and_method_scoped() {
        let wf = WaiverFile {
            waivers: vec![Waiver {
                section: "28. List / VirtualList".into(),
                method: "item_builder".into(),
                reason: "tracked".into(),
                carrier: "v0.2-x".into(),
                detail: None,
            }],
        };
        assert!(matches_waiver(
            "28. List / VirtualList",
            "item_builder",
            &wf
        ));
        // Same section, DIFFERENT method (new drift) — NOT waivered.
        assert!(!matches_waiver(
            "28. List / VirtualList",
            "brand_new_phantom",
            &wf
        ));
        // Same method, different section — NOT waivered.
        assert!(!matches_waiver(
            "29. Table / VirtualTable",
            "item_builder",
            &wf
        ));
    }

    // SEAM-TEST-TAXONOMY: cell=CARD6 × L8; kind=mechanism-witness; mechanism=parse_waiver_text round-trips one (section, method) entry
    #[test]
    fn parse_waiver_text_round_trips() {
        let text = r#"
[[waivers]]
section = "31. FindBar — In-App Search"
method  = "no_regex"
reason  = "pre-existing drift; reconcile pending"
carrier = "v0.2-widgets-doc-reconcile-findbar"
"#;
        let wf = parse_waiver_text(text).expect("parse ok");
        assert_eq!(wf.waivers.len(), 1);
        assert_eq!(wf.waivers[0].section, "31. FindBar — In-App Search");
        assert_eq!(wf.waivers[0].method, "no_regex");
    }
}
