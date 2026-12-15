//! V-22 sketch-admission audit — mechanized form of the four-step
//! grep pipeline introduced in Phase 3.2 P3.2.4 (per STAFF_GUIDE §4
//! AP#16 BINDING).
//!
//! ## What this audit catches
//!
//! Sketch admissions in **production widget paint method bodies** and
//! **`register_children` bodies** — comments matching one of:
//!
//! - `v0.1 sketch`
//! - `presentation-only`
//! - `stub for now`
//! - `v0.1: deliberately a no-op`
//!
//! Per `docs/build/phase3.2/SHIP_AUDIT.md:404`, this is the V-22 step-4
//! grep verbatim. Sketch admissions in widgets that claim AP#11
//! production reach (per `crate::ap11_widgets::AP11_WIDGETS`) are
//! ship-blockers: the user-visible behavior diverges from the widget's
//! rustdoc claims (Class E #21 FormDialog + Class E #22 Sidebar were
//! the canonical motivating carriers; Phase 3.2 P3.2.1 + P3.2.3 closed
//! both).
//!
//! ## Mechanization shape (V-24 per `docs/test_failures.md` §3)
//!
//! Pre-Phase-3.3 the audit ran at ship-time only (per Phase 3.2
//! P3.2.4 SHIP_AUDIT.md). Phase 3.3 P3.3.6 elevates it to:
//!
//! - **Every commit**, via the `.githooks/pre-commit` hook.
//! - **Every CI run**, via the `audit-sketches` CI step.
//!
//! The mechanization preserves V-22's step-4 grep verbatim + applies
//! the three Phase 3.2 P3.2.4 false-positive classifications (per
//! `crate::ap11_widgets::KNOWN_FALSE_POSITIVES`).
//!
//! ## False positive handling (Pitfall 1 of the card)
//!
//! The V-22 grep produces matches in both production paint bodies AND
//! rustdoc-explanatory text. Per `docs/build/phase3.2/SHIP_AUDIT.md`
//! Pitfall (c), the audit operator hand-reviews step-4 matches to
//! filter rustdoc-explanatory false positives. The mechanized audit
//! preserves this by:
//!
//! 1. Restricting matches to lines INSIDE the body of a paint method
//!    (`fn paint(` / `fn __paint(`) or `register_children` body
//!    (`fn register_children(`). Rustdoc `///` lines outside method
//!    bodies are skipped naturally because they sit outside the
//!    brace-matched scan window.
//! 2. Applying the `crate::ap11_widgets::KNOWN_FALSE_POSITIVES`
//!    table for the three Phase 3.2-classified exemptions
//!    (rustdoc-inside-body + registry-tracked-per-AP#10).
//!
//! ## Why pure stdlib
//!
//! No regex / walkdir / ripgrep dependency. The audit is a simple
//! line-oriented scan over a fixed set of paint method bodies in two
//! workspace crates. Pure stdlib keeps the xtask audit step:
//!
//! - Buildable on a fresh checkout (no transitive crate compilation
//!   for a CI prerequisite).
//! - Hermetic (no `cargo install rg` host-dependency).
//! - Pre-commit-hook fast (cold compile ~< 1 s; warm rerun ~ms).

use crate::ap11_widgets::{KnownFalsePositive, KNOWN_FALSE_POSITIVES};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The four sketch-admission patterns per V-22 step-4 grep.
///
/// Order mirrors `docs/build/phase3.2/SHIP_AUDIT.md:404` verbatim
/// (the canonical `rg -n --pcre2` pattern).
pub const SKETCH_PATTERNS: &[&str] = &[
    "v0.1 sketch",
    "presentation-only",
    "stub for now",
    "v0.1: deliberately a no-op",
];

/// Directories scanned by the audit. Paths are workspace-relative
/// (joined to the workspace root at scan time).
///
/// Per `docs/build/phase3.2/SHIP_AUDIT.md:405`:
/// `crates/openapp-widgets/src/` + `crates/openapp-widget/src/`.
pub const SCAN_DIRS: &[&str] = &["crates/openapp-widgets/src", "crates/openapp-widget/src"];

/// A single sketch-admission finding.
#[derive(Debug, Clone)]
pub struct Finding {
    /// Path to the source file, workspace-relative.
    pub file: PathBuf,
    /// 1-based line number.
    pub line_number: usize,
    /// The full line content (trimmed of trailing newline).
    pub line_content: String,
    /// Which of `SKETCH_PATTERNS` matched.
    pub pattern: &'static str,
    /// The enclosing method signature line (best-effort — the most
    /// recent `fn ...(` opening above the match within the same
    /// `impl` block). Used for diagnostics.
    pub enclosing_method: Option<String>,
}

/// The audit's outcome.
#[derive(Debug, Default)]
pub struct AuditReport {
    /// Findings the audit considers ship-blockers (paint-body or
    /// `register_children`-body matches NOT classified as exempt).
    pub blocking_findings: Vec<Finding>,
    /// Findings the audit matched but classified as exempt per
    /// `KNOWN_FALSE_POSITIVES`. Reported for transparency; do NOT
    /// block the commit.
    pub exempt_findings: Vec<Finding>,
    /// Files scanned (workspace-relative paths).
    pub files_scanned: Vec<PathBuf>,
}

impl AuditReport {
    /// True iff the audit found NO blocking findings.
    pub fn is_clean(&self) -> bool {
        self.blocking_findings.is_empty()
    }
}

/// Run the V-22 sketch-admission audit against `workspace_root`.
///
/// Returns an `AuditReport` enumerating both ship-blocking findings
/// (paint-body sketch admissions) and exempt findings (the three
/// Phase 3.2 P3.2.4-classified false positives).
///
/// # Errors
///
/// Returns an `io::Error` if any scanned directory is unreadable or
/// any source file cannot be read. A missing scan directory IS an
/// error — the audit's contract is that the v0.1 widget crates exist.
pub fn audit(workspace_root: &Path) -> io::Result<AuditReport> {
    let mut report = AuditReport::default();

    // Validate the false-positive table at startup per the
    // ap11_widgets::KnownFalsePositive::line_substring contract: each
    // (file, substring) pair MUST be unique within the file. This
    // prevents a non-unique substring from silently exempting the
    // wrong hit after a refactor.
    validate_false_positive_uniqueness(workspace_root)?;

    for dir in SCAN_DIRS {
        let dir_path = workspace_root.join(dir);
        if !dir_path.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "[audit-sketches] scan directory missing: {} (workspace_root: {})",
                    dir_path.display(),
                    workspace_root.display()
                ),
            ));
        }
        scan_directory(&dir_path, workspace_root, &mut report)?;
    }

    Ok(report)
}

/// Scan a single directory's `*.rs` files. Recursive on subdirs (the
/// audit's contract is "every Rust source under the widget crates").
fn scan_directory(dir: &Path, workspace_root: &Path, report: &mut AuditReport) -> io::Result<()> {
    let mut files = Vec::new();
    crate::roster::collect_rs_files(dir, &mut files)?;
    for file in files {
        scan_file(&file, workspace_root, report)?;
    }
    Ok(())
}

/// Scan one `*.rs` file for sketch admissions inside paint / register
/// method bodies.
fn scan_file(file: &Path, workspace_root: &Path, report: &mut AuditReport) -> io::Result<()> {
    let source = crate::walk::read_source(file)?;
    let contents = source.original();
    let workspace_relative = file
        .strip_prefix(workspace_root)
        .unwrap_or(file)
        .to_path_buf();
    report.files_scanned.push(workspace_relative.clone());

    // Line-oriented scan. We track:
    // - the current brace depth (1-based; 0 = file scope, > 0 = inside
    //   some block).
    // - the most recent `fn paint(` / `fn __paint(` / `fn register_children(`
    //   signature with its opening brace depth.
    // A match is "inside the method body" when brace_depth >
    // opening_brace_depth AND opening_brace_depth was set by one of
    // the audited method signatures.

    let mut brace_depth: i32 = 0;
    let mut method_stack: Vec<MethodFrame> = Vec::new();

    for (idx, (line, code)) in contents.lines().zip(source.code().lines()).enumerate() {
        let line_number = idx + 1;

        // Detect method opening BEFORE we adjust brace_depth for this
        // line — the `{` at the end of a method signature line should
        // be counted INTO the body, not the surrounding scope.
        if let Some(method_kind) = detect_audited_method_signature(code) {
            // Mark this depth as "audited body" — every brace below
            // this is inside an audited method. We push the frame
            // when we see the opening brace of this fn.
            method_stack.push(MethodFrame {
                kind: method_kind,
                signature: line.trim().to_string(),
                opened_at_depth: brace_depth,
                body_opened: false,
            });
        }

        // Compute brace deltas on this line.
        let (opens, closes) = (
            code.bytes().filter(|byte| *byte == b'{').count() as i32,
            code.bytes().filter(|byte| *byte == b'}').count() as i32,
        );

        // If the most-recent method-stack entry hasn't seen its `{`
        // yet, and this line has at least one open brace, mark the
        // body opened.
        if let Some(frame) = method_stack.last_mut() {
            if !frame.body_opened && opens > 0 {
                frame.body_opened = true;
            }
        }

        // Is the current line INSIDE an audited method body?
        // We're inside if the deepest audited frame has body_opened
        // AND the current depth (BEFORE applying this line's deltas)
        // is strictly greater than the frame's opened_at_depth.
        let inside_audited_body = method_stack
            .last()
            .map(|f| f.body_opened && brace_depth > f.opened_at_depth)
            .unwrap_or(false);

        // Optional debug trace — set `OPENAPP_AUDIT_SKETCHES_DEBUG=1`
        // to print every matched pattern with its enclosing scope info.
        // Useful for diagnosing why a known-good admission is or is
        // not being reported.
        if debug_enabled() {
            for &pattern in SKETCH_PATTERNS {
                if line.contains(pattern) {
                    eprintln!(
                        "[audit-sketches][debug] {}:{} matched '{}' (depth={}, frames={}, inside_body={})",
                        workspace_relative.display(),
                        line_number,
                        pattern,
                        brace_depth,
                        method_stack.len(),
                        inside_audited_body,
                    );
                    if let Some(f) = method_stack.last() {
                        eprintln!(
                            "[audit-sketches][debug]   top frame: opened_at_depth={}, body_opened={}, sig={}",
                            f.opened_at_depth, f.body_opened, f.signature
                        );
                    }
                }
            }
        }

        if inside_audited_body {
            // Pattern scan.
            for &pattern in SKETCH_PATTERNS {
                if line.contains(pattern) {
                    let finding = Finding {
                        file: workspace_relative.clone(),
                        line_number,
                        line_content: line.to_string(),
                        pattern,
                        enclosing_method: method_stack.last().map(|f| f.signature.clone()),
                    };
                    if is_exempt(&finding) {
                        report.exempt_findings.push(finding);
                    } else {
                        report.blocking_findings.push(finding);
                    }
                    // Only report the FIRST pattern per line (mirrors
                    // V-22 grep behavior: one hit per line).
                    break;
                }
            }
        }

        // Apply brace deltas AFTER pattern scan (so the closing `}` of
        // a method body doesn't suppress a match on that same line —
        // not that we expect one, but the order matters for the
        // outermost closing brace).
        brace_depth += opens;
        brace_depth -= closes;

        // Pop audited frames whose body closed.
        while let Some(frame) = method_stack.last() {
            if frame.body_opened && brace_depth <= frame.opened_at_depth {
                method_stack.pop();
            } else {
                break;
            }
        }
    }

    Ok(())
}

/// One in-flight audited-method frame for the brace-tracking scanner.
#[derive(Debug)]
struct MethodFrame {
    /// Which kind of audited method this is. Tracked for diagnostic
    /// completeness; the audit treats both kinds equivalently per
    /// V-22 step-4 grep scope.
    #[allow(dead_code)]
    kind: AuditedMethodKind,
    /// The trimmed signature line (for diagnostics).
    signature: String,
    /// The brace_depth value AT the start of the signature line (i.e.,
    /// the depth of the enclosing `impl` block). The body opens when
    /// the depth first exceeds this value.
    opened_at_depth: i32,
    /// True once we've seen the `{` that opens this method's body.
    body_opened: bool,
}

/// The kinds of method bodies the audit scans.
///
/// Both kinds carry equal V-22 weight per
/// `docs/build/phase3.2/SHIP_AUDIT.md:401-408` (the step-4 grep targets
/// "paint-body anti-pattern" but the canonical hit at `dialog.rs:329`
/// is in `register_children`, not `paint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum AuditedMethodKind {
    /// `fn paint(...)` or `fn __paint(...)`.
    Paint,
    /// `fn register_children(...)`.
    RegisterChildren,
}

/// Detect whether a line opens one of the audited method signatures.
///
/// Returns `Some(kind)` if so; `None` otherwise.
///
/// Match shape (intentionally lenient): the line must contain one of
/// `fn paint(`, `fn __paint(`, or `fn register_children(` after any
/// leading whitespace/`pub`/etc. We don't try to validate the full
/// signature — false-positive method detection is acceptable (the
/// pattern scan inside the body either finds a sketch admission or
/// doesn't; spurious method detections cost a few extra iterations,
/// never produce a false-positive Finding).
fn detect_audited_method_signature(line: &str) -> Option<AuditedMethodKind> {
    // Skip lines that are entirely a comment (//).
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") {
        return None;
    }
    if line.contains("fn paint(") || line.contains("fn __paint(") {
        return Some(AuditedMethodKind::Paint);
    }
    if line.contains("fn register_children(") {
        return Some(AuditedMethodKind::RegisterChildren);
    }
    None
}

/// Count `{` and `}` characters on the line, skipping characters
/// inside line comments (`//`) and string literals (`"..."`).
///
/// This is a heuristic — full-fidelity Rust lexing is out of scope
/// for an audit grep. The widget crates use straightforward Rust
/// syntax; the simple heuristic produces correct brace tracking for
/// the canonical cases.
///
/// Rust-specific gotchas handled:
/// - **Lifetime markers** (`'static`, `'a`, `'_`): the unmatched `'`
///   in `'static` MUST NOT toggle a char-literal scope (it has no
///   closing `'`). We disambiguate by requiring a char literal to
///   match the shape `'X'` or `'\X'` (single char or escape sequence
///   followed by a closing quote within ~4 bytes); otherwise the
///   `'` is treated as a lifetime marker and ignored.
/// - **Block comments** `/* ... */`: we do not currently track these;
///   the widget crates rely on `//` line comments. Block-comment
///   braces in production widget paint bodies would be unusual and
///   are out of v0.1 scope; a future card can extend if needed.
/// - **Raw strings** `r"..."` / `r#"..."#`: not currently tracked.
///   Widget paint bodies don't use raw strings in v0.1.
#[cfg(test)]
fn count_braces_outside_strings_and_comments(line: &str) -> (i32, i32) {
    let source = crate::walk::lex(line).expect("complete audit line must lex");
    (
        source.code().bytes().filter(|byte| *byte == b'{').count() as i32,
        source.code().bytes().filter(|byte| *byte == b'}').count() as i32,
    )
}

/// Validate the `KNOWN_FALSE_POSITIVES` table: every entry's
/// `line_substring` MUST be unique within its file. This guards
/// against a refactor that introduces a second occurrence and would
/// silently exempt the wrong hit.
fn validate_false_positive_uniqueness(workspace_root: &Path) -> io::Result<()> {
    for fp in KNOWN_FALSE_POSITIVES {
        let path = workspace_root.join(fp.file);
        if !path.exists() {
            // The file may have been moved/renamed; this is a real
            // failure of the allowlist's stable-anchor contract.
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "[audit-sketches] known-false-positive file not found: {} \
                     (allowlist entry: '{}'). \
                     Update KNOWN_FALSE_POSITIVES in xtask/src/ap11_widgets.rs.",
                    path.display(),
                    fp.line_substring
                ),
            ));
        }
        let contents = fs::read_to_string(&path)?;
        let matches: usize = contents
            .lines()
            .filter(|line| line.contains(fp.line_substring))
            .count();
        if matches == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "[audit-sketches] known-false-positive substring not found in {}: '{}'. \
                     The file was likely refactored; update or remove the allowlist entry.",
                    fp.file, fp.line_substring
                ),
            ));
        }
        if matches > 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "[audit-sketches] known-false-positive substring NON-UNIQUE in {}: '{}' \
                     matches {} lines. Tighten the line_substring in \
                     xtask/src/ap11_widgets.rs::KNOWN_FALSE_POSITIVES to a unique anchor.",
                    fp.file, fp.line_substring, matches
                ),
            ));
        }
    }
    Ok(())
}

/// Test whether a finding matches any `KNOWN_FALSE_POSITIVES` entry.
fn is_exempt(finding: &Finding) -> bool {
    KNOWN_FALSE_POSITIVES
        .iter()
        .any(|fp: &KnownFalsePositive| matches_false_positive(finding, fp))
}

fn matches_false_positive(finding: &Finding, fp: &KnownFalsePositive) -> bool {
    crate::rel_posix(&finding.file) == fp.file && finding.line_content.contains(fp.line_substring)
}

/// Verbose-only debug aid: scan a single file with brace-depth +
/// audited-frame tracing enabled. Set
/// `OPENAPP_AUDIT_SKETCHES_DEBUG=1` to enable inside the production
/// scan path.
fn debug_enabled() -> bool {
    std::env::var_os("OPENAPP_AUDIT_SKETCHES_DEBUG").is_some()
}

/// Print an `AuditReport` to stderr in a human-readable form.
///
/// Mimics the `rg -n` output shape so the diagnostics line up with
/// what a developer would see running V-22's step-4 grep directly.
pub fn print_report(report: &AuditReport) {
    eprintln!(
        "[audit-sketches] scanned {} file(s)",
        report.files_scanned.len()
    );

    if !report.exempt_findings.is_empty() {
        eprintln!(
            "[audit-sketches] {} exempt finding(s) (classified per SHIP_AUDIT.md):",
            report.exempt_findings.len()
        );
        for f in &report.exempt_findings {
            eprintln!(
                "  {}:{}: {}",
                f.file.display(),
                f.line_number,
                f.line_content.trim()
            );
        }
    }

    if report.blocking_findings.is_empty() {
        eprintln!("[audit-sketches] PASS — no blocking sketch admissions");
    } else {
        eprintln!(
            "[audit-sketches] FAIL — {} blocking sketch admission(s):",
            report.blocking_findings.len()
        );
        for f in &report.blocking_findings {
            eprintln!(
                "  {}:{}: matched '{}'",
                f.file.display(),
                f.line_number,
                f.pattern
            );
            eprintln!("    line:   {}", f.line_content.trim());
            if let Some(sig) = &f.enclosing_method {
                eprintln!("    method: {}", sig);
            }
        }
        eprintln!();
        eprintln!(
            "[audit-sketches] To fix: replace the v0.1 sketch with a real \
             implementation, or — if the surface is registry-tracked per \
             AP#10 BINDING — add an entry to \
             xtask/src/ap11_widgets.rs::KNOWN_FALSE_POSITIVES citing the \
             deferral docket."
        );
    }
}

/// Run the audit + print + return a process-exit-style code.
///
/// `0` = clean (no blocking findings). `1` = at least one blocking
/// finding. `2` = audit infrastructure failure (missing scan dir,
/// false-positive table corrupted, etc.).
pub fn run(workspace_root: &Path) -> i32 {
    match audit(workspace_root) {
        Ok(report) => {
            print_report(&report);
            if report.is_clean() {
                0
            } else {
                1
            }
        }
        Err(e) => {
            eprintln!("[audit-sketches] ERROR: {e}");
            2
        }
    }
}

/// Resolve the workspace root from the current process environment.
///
/// Strategy: walk parents from `CARGO_MANIFEST_DIR` (set by cargo when
/// invoked via `cargo xtask`) until a directory containing both
/// `Cargo.toml` and `xtask/` is found. Falls back to the current
/// working directory.
pub fn resolve_workspace_root() -> PathBuf {
    crate::walk::resolve_workspace_root()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brace_counter_skips_string_contents() {
        // Strings with braces should not contribute to the count.
        let (o, c) = count_braces_outside_strings_and_comments(r#"let s = "{}{}";"#);
        assert_eq!(o, 0);
        assert_eq!(c, 0);
    }

    #[test]
    fn brace_counter_skips_line_comments() {
        let (o, c) = count_braces_outside_strings_and_comments("fn foo() { // }}}");
        assert_eq!(o, 1);
        assert_eq!(c, 0);
    }

    #[test]
    fn brace_counter_basic_arithmetic() {
        let (o, c) = count_braces_outside_strings_and_comments("} { } {");
        assert_eq!(o, 2);
        assert_eq!(c, 2);
    }

    #[test]
    fn brace_counter_handles_lifetime_markers() {
        // 'static and 'a are lifetimes, not char literals — they
        // must not toggle string-like skipping.
        let (o, c) = count_braces_outside_strings_and_comments(
            "fn paint(&self, ctx: &'static mut PaintCtx<'_>, bounds: Rect) {",
        );
        assert_eq!(o, 1);
        assert_eq!(c, 0);

        // Multiple lifetimes + a brace literal in the body.
        let (o, c) = count_braces_outside_strings_and_comments(
            "impl<'a, F: FormFields> Renderable for FormDialog<F> { let _ = 'b: { 0 }; }",
        );
        assert_eq!(o, 2);
        assert_eq!(c, 2);
    }

    #[test]
    fn brace_counter_handles_real_char_literals() {
        // Real char literals should be skipped.
        let (o, c) = count_braces_outside_strings_and_comments("let c = '}'; let d = '{';");
        // Inside the char literals; should NOT count.
        assert_eq!(o, 0);
        assert_eq!(c, 0);
    }

    #[test]
    fn detect_paint_method_signature() {
        assert_eq!(
            detect_audited_method_signature("    fn paint(&self, ctx: &mut PaintCtx) {"),
            Some(AuditedMethodKind::Paint)
        );
        assert_eq!(
            detect_audited_method_signature("    fn __paint(&self) {"),
            Some(AuditedMethodKind::Paint)
        );
        assert_eq!(
            detect_audited_method_signature("    fn register_children(&mut self) {"),
            Some(AuditedMethodKind::RegisterChildren)
        );
        assert_eq!(
            detect_audited_method_signature("    fn other(&self) {"),
            None
        );
        // Comment lines should not match.
        assert_eq!(
            detect_audited_method_signature("    // fn paint(&self) {"),
            None
        );
    }
}
