//! D14 test-taxonomy attribute mechanism foundation (Phase 3.3 P3.3.14a).
//!
//! Per parent umbrella [P3.3.14] + card spec [P3.3.14a]: this module
//! lands the **test-taxonomy attribute mechanism** as a **comment
//! convention** (chosen over proc-macro per the card's "Maker's choice"
//! framing — lower implementation cost; explicit per-test; no new
//! crate workspace surface).
//!
//! [P3.3.14]: ../../../../docs/build/phase3.3/p3-3-14-d14-test-integrity-mechanism-witness.md
//! [P3.3.14a]: ../../../../docs/build/phase3.3/p3-3-14a-d14-test-taxonomy-attribute-mechanism.md
//!
//! ## What this audit catches (foundation scope — informational only)
//!
//! For every test function declared via `#[test]` / `#[tokio::test]`
//! across the scanned roots (workspace + per-crate `tests/`), the audit
//! looks for a **SEAM-TEST-TAXONOMY** comment on the contiguous lines
//! immediately preceding the `fn <name>(` line (skipping intervening
//! `#[...]` attributes). The expected shape is:
//!
//! ```text
//! // SEAM-TEST-TAXONOMY: cell=Dn × Lm; mechanism=<short description>
//! ```
//!
//! Foundation semantics: the audit ENUMERATES every test + reports
//! whether each has a taxonomy comment. The audit does NOT fail on
//! missing taxonomies — the foundation card is informational-only.
//! Consumer card **P3.3.14b** (mechanism-witness audit step) flips
//! the contract to ship-gate semantics + per-test mechanism witness;
//! **P3.3.14c** lands the per-test cell mapping; **P3.3.14d** binds
//! flake quarantine + fix1 protocol via `--exclude-flake-tolerated`.
//! See STAFF_GUIDE §4 AP#17 + AP#18 for the BINDING discipline.
//!
//! ## Why comment convention vs proc-macro
//!
//! Per the card's Sub-deliverable A "Maker's choice; document":
//!
//! 1. **No new workspace crate surface.** Proc-macros require a
//!    dedicated `crates/openapp-test-taxonomy/` crate with
//!    `proc-macro = true` + a `syn` / `quote` dependency tree.
//!    The comment convention requires zero new dependencies + zero
//!    workspace surface.
//! 2. **Inheritance with V-N precedent.** The V-22 sketch-admission
//!    audit (`crate::audit_sketches`) already uses a comment-based
//!    convention (`v0.1 sketch`, etc.); the V-27 widget rustdoc audit
//!    (`crate::audit_rustdoc`) uses a `// V27-OK:` escape comment.
//!    AP#17 inherits the same shape rather than introducing a new
//!    procedural mechanism for a single dimension.
//! 3. **AST-stability cost.** Proc-macros couple test files to a
//!    `[dev-dependencies]` entry; rebuild churn compounds across
//!    `cargo check -p <crate>` cycles. The comment is invisible to
//!    rustc and free at build time.
//! 4. **14b parser surface.** The mechanism-witness audit step
//!    (P3.3.14b) parses test files to enumerate the taxonomy + run
//!    each test with the mechanism removed. A comment-based mechanism
//!    requires the same line-oriented parser as any V-N audit — no
//!    `syn` dependency on the audit side either.
//!
//! Trade-off accepted: comments lack compile-time validation
//! (a typo'd `// SEAM-TEST-TAXONOMY:` produces a missing-taxonomy
//! finding, not a build error). The foundation audit catches this
//! by enumeration; the consumer cards (14b/c) lift to ship-gate.
//!
//! ## Scan scope (foundation — workspace-wide test files)
//!
//! The audit walks every `*.rs` file under:
//!
//! - `tests/` (workspace-root integration tests).
//! - `crates/*/tests/` (per-crate integration tests).
//! - `crates/*/src/` (in-source `#[cfg(test)] mod tests` blocks).
//! - `xtask/tests/` (xtask integration tests).
//!
//! Pure stdlib (no `walkdir` / `glob` dependency); recursive descent
//! manually implemented per the same shape as `crate::audit_rustdoc`.
//!
//! ## Foundation-only — what THIS card does NOT do
//!
//! Per the card's "Foundation-only scope" binding contract:
//!
//! - **NO ship-gate.** `run()` returns 0 even with missing taxonomies.
//!   Consumer card P3.3.14b flips this contract.
//! - **NO mechanism-witness execution.** The audit reads taxonomy
//!   comments; it does NOT run tests with mechanisms removed. That
//!   capability lands in P3.3.14b.
//! - **NO per-test cell mapping.** The card enumerates whether each
//!   test has a comment; it does NOT build a cell→tests cross-index.
//!   That capability lands in P3.3.14c.
//! - **NO flake quarantine.** The flake-tolerated kind appears in the
//!   marker grammar (per parent umbrella sub-deliverable A) but no
//!   quarantine list is shipped. P3.3.14d delivers that.
//! - **NO matrix cell flip.** D14 cells stay ◐ Partial — the foundation
//!   alone is insufficient. Consumer cards 14b/c/d collectively close
//!   D14 × all 8 cells per the umbrella's Sub-deliverable G.
//!
//! ## API surface (foundation; consumed by P3.3.14b/c/d)
//!
//! Re-usable surface (the consumer cards build on top of):
//!
//! - `resolve_workspace_root` — walks parents from `CARGO_MANIFEST_DIR`.
//! - `xtask::roster` — metadata members and their complete source inputs.
//! - `MARKER` — the canonical comment marker string.
//! - `TestKind` — taxonomy kind enumeration.
//! - `Taxonomy` — parsed `(cell, kind, mechanism)` triple.
//! - `TestEntry` — one enumerated test + its taxonomy (or `None`).
//! - `AuditReport` — full report (annotated + un-annotated counts).
//! - `enumerate_tests` — entry point for consumer cards.
//! - `parse_taxonomy_comment` — line-oriented parser (re-used by 14b).
//! - `print_report` — human-readable diagnostic.
//! - `run` — binary entry; informational-only exit 0 / 2 (tool error).
//!
//! ## Cross-references
//!
//! - STAFF_GUIDE §4 AP#17 (BINDING from Phase 3.3 onward).
//! - Parent umbrella `docs/build/phase3.3/p3-3-14-d14-test-integrity-mechanism-witness.md`.
//! - Sibling cards: 14b (audit step), 14c (per-test cell map), 14d (flake quarantine).
//! - AP#15 BINDING: Class E #24 fix1 (`42ab8f1`) is the live witness.

use std::collections::BTreeMap;
#[cfg(test)]
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Canonical taxonomy-comment marker. Lines starting with this string
/// (after `//` + optional whitespace) are taxonomy declarations.
pub const MARKER: &str = "SEAM-TEST-TAXONOMY:";

// Workspace-relative directory prefixes scanned by the audit.
//
// The audit recurses each entry, picking up `*.rs` files only. Order
// is fixed for deterministic reporting.
// Cargo metadata owns enrollment.

/// Taxonomy kind — what role the test plays in the matrix.
///
/// Per parent umbrella Sub-deliverable A: four canonical kinds. The
/// foundation parser accepts any of them; the audit step (P3.3.14b)
/// applies kind-specific mechanism-witness behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestKind {
    /// **Mechanism-witness** — the test asserts on the actual mechanism
    /// claimed; P3.3.14b runs the test with the mechanism removed +
    /// asserts FAIL. This is the load-bearing kind for D14 closure.
    MechanismWitness,
    /// **Ship-gate** — V-N criterion test; gates a release.
    ShipGate,
    /// **Diagnostic** — minimal reproducer or theory-specific panic
    /// (per AP#15). May be `#[ignore]`'d.
    Diagnostic,
    /// **Flake-tolerated** — known-flake quarantined by P3.3.14d.
    /// Excluded from the mechanism-witness audit but kept in the
    /// suite for signal value.
    FlakeTolerated,
}

impl TestKind {
    /// Parse a kind string (case-insensitive; hyphens vs underscores
    /// both accepted).
    pub fn parse(s: &str) -> Option<Self> {
        let normalized = s.trim().to_ascii_lowercase().replace('_', "-");
        match normalized.as_str() {
            "mechanism-witness" => Some(Self::MechanismWitness),
            "ship-gate" => Some(Self::ShipGate),
            "diagnostic" => Some(Self::Diagnostic),
            "flake-tolerated" => Some(Self::FlakeTolerated),
            _ => None,
        }
    }

    /// Canonical string form (kebab-case).
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MechanismWitness => "mechanism-witness",
            Self::ShipGate => "ship-gate",
            Self::Diagnostic => "diagnostic",
            Self::FlakeTolerated => "flake-tolerated",
        }
    }
}

/// Parsed taxonomy declaration (cell + kind + mechanism).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taxonomy {
    /// The cell coordinate — free-form per the comment grammar
    /// (`"Dn × Lm"` or `"Dn x Lm"`; the foundation parser does NOT
    /// validate against the matrix structure — that lands in P3.3.14c).
    pub cell: String,
    /// Test kind. Defaults to `TestKind::MechanismWitness` when the
    /// `kind=` segment is omitted (the historically-canonical kind per
    /// the Class E #24 fix1 witness shape).
    pub kind: TestKind,
    /// Short mechanism description (free-form prose).
    pub mechanism: String,
}

/// One enumerated test function + its parsed taxonomy (or `None` if
/// no taxonomy comment precedes the `#[test]` declaration).
#[derive(Debug, Clone)]
pub struct TestEntry {
    /// Workspace-relative path to the source file.
    pub file: PathBuf,
    /// 1-based line number of the `fn <name>(` line.
    pub line_number: usize,
    /// Test function identifier (no parameters).
    pub name: String,
    /// Whether the test is `#[ignore]`'d.
    pub is_ignored: bool,
    /// Parsed taxonomy or `None` if the comment is missing /
    /// unparseable.
    pub taxonomy: Option<Taxonomy>,
}

/// Audit report — every test enumerated + bucketed by taxonomy status.
#[derive(Debug, Clone, Default)]
pub struct AuditReport {
    /// Tests with a parseable taxonomy comment.
    pub annotated: Vec<TestEntry>,
    /// Tests with NO taxonomy comment.
    pub unannotated: Vec<TestEntry>,
    /// Files scanned (for diagnostic).
    pub files_scanned: usize,
}

impl AuditReport {
    /// Total tests enumerated.
    pub fn total(&self) -> usize {
        self.annotated.len() + self.unannotated.len()
    }

    /// Whether every enumerated test has a parseable taxonomy.
    ///
    /// Foundation card returns true even when false — the binary
    /// `run()` exit code is informational. Consumer P3.3.14b flips
    /// this to ship-gate semantics.
    pub fn fully_annotated(&self) -> bool {
        self.unannotated.is_empty()
    }
}

/// Resolve the workspace root by walking parents from
/// `CARGO_MANIFEST_DIR` until both `Cargo.toml` (workspace member)
/// and `xtask/` are siblings.
///
/// Mirrors `crate::audit_rustdoc::resolve_workspace_root` and
/// `crate::audit_sketches::resolve_workspace_root` — same shape.
pub fn resolve_workspace_root() -> PathBuf {
    crate::walk::resolve_workspace_root()
}

/// Parse a single taxonomy comment line.
///
/// Accepts the canonical grammar:
///
/// ```text
/// // SEAM-TEST-TAXONOMY: cell=Dn × Lm; kind=mechanism-witness; mechanism=<short description>
/// ```
///
/// Field separator is `;`; key/value separator is `=`. Whitespace
/// around fields is trimmed. The `kind=` segment is optional; when
/// omitted it defaults to `TestKind::MechanismWitness` (the
/// historically-canonical kind).
///
/// Returns `None` if the line lacks the canonical `MARKER` OR the
/// required `cell=` / `mechanism=` segments.
pub fn parse_taxonomy_comment(line: &str) -> Option<Taxonomy> {
    let after_slashes = line.trim_start().strip_prefix("//")?.trim_start();
    let after_marker = after_slashes.strip_prefix(MARKER)?.trim_start();

    let mut cell: Option<String> = None;
    let mut kind = TestKind::MechanismWitness;
    let mut mechanism: Option<String> = None;

    for segment in after_marker.split(';') {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        // P4.27c-1 cold verifier ae4ea02a95e66c0b6 (2026-05-20) finding:
        // segments without `=` are informational annotations (e.g.,
        // `D9 BINDING witnessed by light vs dark golden divergence`)
        // mixed into the `;`-separated marker line. Pre-fix the `?`
        // here SHORT-CIRCUITED the whole function on the first such
        // segment, silently dropping the test from the annotated set.
        // Affected P4.27b's 3 ship-gate annotations — they were never
        // counted by audit-test-taxonomy as ship-gates (they still ran
        // GREEN as tests, but the workspace ship-gate count
        // under-reported). Fix: skip unparseable segments rather than
        // abort the whole parse. Required structural segments (cell,
        // mechanism) are still validated below via the `?`s on
        // `Some(Taxonomy { cell: cell?, ..., mechanism: mechanism? })`.
        let (key, value) = match segment.split_once('=') {
            Some(pair) => pair,
            None => continue,
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim().to_string();
        match key.as_str() {
            "cell" => cell = Some(value),
            "kind" => kind = TestKind::parse(&value)?,
            "mechanism" => mechanism = Some(value),
            _ => {}
        }
    }

    Some(Taxonomy {
        cell: cell?,
        kind,
        mechanism: mechanism?,
    })
}

/// Compute, for each line in `source`, whether the line BEGINS while
/// the lexer is inside a `"..."` string literal or `r#"..."#` raw
/// string literal.
///
/// Pure-stdlib forward scan; tracks:
///
/// - Plain double-quoted strings (`"..."`) with `\"` backslash-escape
///   recognition.
/// - Raw strings of the form `r#...#"..."#...#` with 0-N leading `#`s.
/// - Line comments (`// ...`) — once a `//` appears outside a string,
///   the rest of the line is ignored.
///
/// Block comments (`/* ... */`) are NOT tracked specifically; they're
/// rare in test files and the audit's failure mode under a block-
/// commented `#[test]` is to overreport (false positive into the
/// "unannotated" bucket), which is acceptable.
///
/// Returns a `Vec<bool>` of length `lines.count()` where `out[i]`
/// indicates whether line `i` BEGINS while in a string literal.
///
/// Foundation P3.3.14a shipped without this guard — it produced 6
/// false-positive "annotated" tests inside `audit_test_taxonomy.rs`'s
/// own multi-line string fixtures. P3.3.14b's fixture-scope filter
/// closes the AP#11 forward obligation #1 registered by 14a.
pub fn line_starts_in_string_literal(source: &str) -> Vec<bool> {
    crate::walk::lex(source)
        .expect("complete Rust lexical spans")
        .line_starts_in_literal()
}

/// Enumerate every test in a single source file.
///
/// Looks for `#[test]` / `#[tokio::test]` attributes followed (after
/// any intervening `#[...]` attributes) by a `fn <name>(` declaration.
/// The taxonomy comment (if any) is read from the contiguous `// ...`
/// lines IMMEDIATELY ABOVE the first `#[test]` attribute (skipping
/// intervening attribute lines but NOT blank lines — a blank line
/// breaks the contiguous comment block).
///
/// **Fixture-scope filter (P3.3.14b).** Test attributes occurring
/// inside `"..."` / `r#"..."#` string literals (typically multi-line
/// fixtures in audit-module unit tests) are skipped — see
/// `line_starts_in_string_literal`. Closes the AP#11 forward
/// obligation #1 registered by 14a (the foundation reported 6 false
/// positives inside `xtask/src/audit_test_taxonomy.rs`'s own fixtures).
pub fn enumerate_file(workspace_root: &Path, file: &Path) -> io::Result<Vec<TestEntry>> {
    let lexical = crate::walk::read_source(file)?;
    let source = lexical.original();
    let lines: Vec<&str> = source.lines().collect();
    let code_lines: Vec<&str> = lexical.code().lines().collect();
    let mut byte = 0;
    let offsets: Vec<_> = source
        .split_inclusive('\n')
        .map(|line| {
            let at = byte;
            byte += line.len();
            at
        })
        .collect();
    let rel = file
        .strip_prefix(workspace_root)
        .unwrap_or(file)
        .to_path_buf();

    let mut entries = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = code_lines[i].trim_start();
        let is_test_attr = line.starts_with("#[test]")
            || line.starts_with("#[tokio::test")
            || line.starts_with("#[test(");
        if !is_test_attr {
            i += 1;
            continue;
        }
        // The one lexical code view removes nested comments, chars and
        // inline literals.

        // Found a #[test] attribute. Walk forward through additional
        // `#[...]` attributes (e.g. `#[ignore]`, `#[should_panic]`,
        // `#[cfg(...)]`) to locate the `fn <name>(` line.
        let mut is_ignored = false;
        let mut j = i;
        let mut attribute_depth = 0isize;
        while j < code_lines.len() {
            let trimmed = code_lines[j].trim_start();
            if trimmed.starts_with("#[ignore") {
                is_ignored = true;
            }
            if attribute_depth > 0 || trimmed.starts_with("#[") {
                attribute_depth += trimmed.bytes().filter(|byte| *byte == b'[').count() as isize
                    - trimmed.bytes().filter(|byte| *byte == b']').count() as isize;
                j += 1;
                continue;
            }
            if trimmed.is_empty() {
                j += 1;
                continue;
            }
            break;
        }
        if j >= lines.len() {
            break;
        }
        let fn_line = code_lines[j].trim_start();
        // Accept both `fn name(` and `pub(crate) fn name(` etc.; we
        // strip leading `pub` / `async` / `unsafe` / `extern` / `const`
        // / whitespace tokens before the `fn` keyword.
        let after_fn = match fn_line.split_once("fn ") {
            Some((_, rest)) => rest,
            None => {
                i = j + 1;
                continue;
            }
        };
        let name: String = after_fn
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if name.is_empty() {
            i = j + 1;
            continue;
        }

        // Walk backwards from i looking for taxonomy comment. Comment
        // block is contiguous `//` lines (possibly indented) above the
        // `#[test]` attribute, with no blank-line break.
        let mut taxonomy: Option<Taxonomy> = None;
        if i > 0 {
            let mut k = i;
            while k > 0 {
                let candidate = lines[k - 1].trim_start();
                if candidate.is_empty() {
                    break;
                }
                let at = offsets[k - 1] + lines[k - 1].len() - candidate.len();
                if !candidate.starts_with("//") || !lexical.line_comment_at(at) {
                    break;
                }
                if let Some(parsed) = parse_taxonomy_comment(candidate) {
                    taxonomy = Some(parsed);
                    break;
                }
                k -= 1;
            }
        }

        entries.push(TestEntry {
            file: rel.clone(),
            line_number: j + 1,
            name,
            is_ignored,
            taxonomy,
        });

        i = j + 1;
    }

    Ok(entries)
}

/// Recursively enumerate `*.rs` files under `dir`.
///
/// Skips `target/`, hidden directories (`.*`), and symlinks (avoids
/// re-walking when CARGO_TARGET_DIR or similar lands inside the
/// scanned tree).
#[cfg(test)]
fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    crate::walk::collect_rs_files(dir, out)
}

/// Enumerate every test across the Cargo workspace roster.
///
/// Foundation entry point — consumer cards (P3.3.14b/c/d) call this
/// and apply additional logic (mechanism-witness execution,
/// per-test cell mapping, flake-tolerated filtering).
pub fn enumerate_tests(workspace_root: &Path) -> io::Result<AuditReport> {
    let mut report = AuditReport::default();
    let roster = crate::roster::load(workspace_root)?;
    let files = roster.source_files()?;
    report.files_scanned = files.len();
    for file in files {
        for entry in enumerate_file(workspace_root, &file)? {
            if entry.taxonomy.is_some() {
                report.annotated.push(entry);
            } else {
                report.unannotated.push(entry);
            }
        }
    }
    Ok(report)
}

/// Print a human-readable summary of the audit.
pub fn print_report(report: &AuditReport) {
    eprintln!(
        "[audit-test-taxonomy] scanned {} file(s); enumerated {} test(s)",
        report.files_scanned,
        report.total()
    );
    eprintln!(
        "[audit-test-taxonomy]   annotated: {}, unannotated: {}",
        report.annotated.len(),
        report.unannotated.len()
    );
    if !report.annotated.is_empty() {
        let mut kind_counts = [0usize; 4];
        for entry in &report.annotated {
            if let Some(tax) = &entry.taxonomy {
                let idx = match tax.kind {
                    TestKind::MechanismWitness => 0,
                    TestKind::ShipGate => 1,
                    TestKind::Diagnostic => 2,
                    TestKind::FlakeTolerated => 3,
                };
                kind_counts[idx] += 1;
            }
        }
        eprintln!(
            "[audit-test-taxonomy]   by kind: mechanism-witness={} ship-gate={} diagnostic={} flake-tolerated={}",
            kind_counts[0], kind_counts[1], kind_counts[2], kind_counts[3]
        );
    }
    if report.fully_annotated() {
        eprintln!("[audit-test-taxonomy] PASS — every test has a parseable taxonomy comment");
    } else {
        eprintln!(
            "[audit-test-taxonomy] informational — {} test(s) lack a taxonomy comment (foundation card; consumer P3.3.14b lifts to ship-gate)",
            report.unannotated.len()
        );
    }
}

/// Compute per-crate `ship-gate` test counts from an `AuditReport`.
///
/// **P4.26l extension.** AP#19 BINDING ship-gate promotions raise the
/// per-crate ship-gate count as a tracked metric. The DevTools surface
/// (post-P4.26l) is the load-bearing example: ≥6 ship-gate tests
/// across L0/L1/L8 cells gate the workspace per the SHIP_AUDIT.md
/// § "DevTools ship-gates" subsection.
///
/// Returns a `BTreeMap` keyed by crate-relative scan-root prefix
/// (e.g., `"crates/openapp-devtools"`, `"tests"`, `"xtask"`) with the
/// count of `kind=ship-gate` annotated tests under each prefix.
/// Crates with zero ship-gates do NOT appear in the map (callers that
/// want the full crate list read the metadata roster separately).
///
/// Key derivation: each entry's `file` path is matched against the
/// known crate-prefix shapes — `crates/<name>/...` or `tests/...` or
/// `xtask/...`. The longest matching prefix wins so
/// `crates/openapp-devtools/tests/foo.rs` keys to
/// `crates/openapp-devtools` (not just `crates`).
pub fn build_ship_gate_per_crate(report: &AuditReport) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for entry in &report.annotated {
        if let Some(tax) = &entry.taxonomy {
            if tax.kind != TestKind::ShipGate {
                continue;
            }
            let path_str = crate::rel_posix(&entry.file);
            let key = if let Some(rest) = path_str.strip_prefix("crates/") {
                if let Some((crate_name, _)) = rest.split_once('/') {
                    format!("crates/{crate_name}")
                } else {
                    "crates".to_string()
                }
            } else if path_str.starts_with("tests/") {
                "tests".to_string()
            } else if path_str.starts_with("xtask/") {
                "xtask".to_string()
            } else {
                "other".to_string()
            };
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    counts
}

/// Print the per-crate ship-gate count summary in a line-oriented
/// format that downstream tooling can grep for.
///
/// **P4.26l extension.** Emitted after `print_report` when the
/// report contains ≥1 ship-gate annotated test. The DevTools per-crate
/// count is the tracked metric introduced by P4.26l per AP#19 BINDING.
pub fn print_ship_gate_per_crate(counts: &BTreeMap<String, usize>) {
    if counts.is_empty() {
        return;
    }
    let total: usize = counts.values().sum();
    eprintln!(
        "[audit-test-taxonomy ship-gate-per-crate] {} ship-gate test(s) across {} crate-root(s)",
        total,
        counts.len()
    );
    for (prefix, count) in counts {
        eprintln!("[audit-test-taxonomy ship-gate-per-crate]   {prefix}: {count}");
    }
}

/// Build a deterministic cell -> tests cross-index from an
/// `AuditReport`.
///
/// Each annotated test entry contributes ONE row keyed by its
/// canonical cell string (e.g., `"D7 × L4"`). Tests without a parsed
/// taxonomy are skipped; this is the cell-mapping consumer (P3.3.14c)
/// shape — un-annotated tests are reported separately by
/// `print_report` and do not pollute the cell index.
///
/// Returns a `BTreeMap` so the key ordering is stable across
/// invocations (alphanumeric by cell string), which the downstream
/// `print_report_by_cell` formatter relies on for deterministic
/// output.
///
/// Per AP#11 forward obligation #5 from P3.3.14a (registered in
/// `docs/compaction_temp.md` §10): the consumer card MUST build a
/// cell -> tests cross-index so the TEST_MATRIX §4 row D14 cell
/// flips can cite specific tests per cell. This function IS that
/// primitive.
pub fn build_cell_index(report: &AuditReport) -> BTreeMap<String, Vec<TestEntry>> {
    let mut index: BTreeMap<String, Vec<TestEntry>> = BTreeMap::new();
    for entry in &report.annotated {
        if let Some(tax) = &entry.taxonomy {
            index
                .entry(tax.cell.clone())
                .or_default()
                .push(entry.clone());
        }
    }
    index
}

/// Filter an `AuditReport` to exclude `flake-tolerated` kind tests
/// from the annotated bucket.
///
/// **P3.3.14d flake-quarantine primitive.** Tests annotated with
/// `kind=flake-tolerated` are quarantined: they remain in the suite
/// for signal value (cargo still runs them) but are EXCLUDED from
/// the strict mechanism-witness audit pipeline + downstream consumer
/// cross-indexes. The exclusion semantics live here as a re-usable
/// primitive so consumers (`--by-cell` + `--strict` + future
/// `audit-test-matrix`) can share one definition of "quarantined".
///
/// Returns a NEW `AuditReport` with:
///
/// - `annotated` — every entry from the input whose taxonomy kind is
///   NOT `FlakeTolerated`. Order preserved.
/// - `unannotated` — copied verbatim (un-annotated tests are not
///   classifiable; the foundation P3.3.14a deferral framing applies).
/// - `files_scanned` — copied verbatim.
///
/// **Idempotence.** `filter_excluding_flake_tolerated(filter_excluding_flake_tolerated(r))`
/// equals `filter_excluding_flake_tolerated(r)` — a second pass is a
/// no-op because the first pass has already removed every flake-
/// tolerated entry.
///
/// **Empty-input shape.** An empty input report yields an empty
/// output report (both buckets empty; `files_scanned == 0`). Useful
/// as a default for downstream consumers.
///
/// Per parent umbrella P3.3.14 Sub-deliverable F + STAFF_GUIDE §4
/// AP#18: the flake-quarantine discipline distinguishes masked tests
/// (→ fix1 follow-on per Class E #24 precedent) from true flakes
/// (→ `kind=flake-tolerated` + quarantine via this filter +
/// Phase-4 deferral per AP#10). The masked-test branch is the
/// load-bearing surface for D14 closure; the true-flake branch keeps
/// the suite signal-clean without losing the test's witness value.
pub fn filter_excluding_flake_tolerated(report: &AuditReport) -> AuditReport {
    let annotated: Vec<TestEntry> = report
        .annotated
        .iter()
        .filter(|entry| {
            entry
                .taxonomy
                .as_ref()
                .map(|t| t.kind != TestKind::FlakeTolerated)
                .unwrap_or(true)
        })
        .cloned()
        .collect();
    AuditReport {
        annotated,
        unannotated: report.unannotated.clone(),
        files_scanned: report.files_scanned,
    }
}

/// Print the cell -> tests cross-index in a deterministic human-
/// readable shape: one cell header per group, then each test on its
/// own indented line with the `path::test_name (kind=..)` format.
///
/// The output is line-oriented so downstream tooling can grep for
/// `[audit-test-taxonomy by-cell]` to harvest the rows. Test entries
/// inside each cell are sorted by `(file, line_number)` so the
/// output is reproducible (matches the `enumerate_file` in-file
/// ordering).
pub fn print_report_by_cell(index: &BTreeMap<String, Vec<TestEntry>>) {
    eprintln!(
        "[audit-test-taxonomy by-cell] {} distinct cell(s) annotated",
        index.len()
    );
    for (cell, entries) in index {
        eprintln!(
            "[audit-test-taxonomy by-cell] {} ({} test(s))",
            cell,
            entries.len()
        );
        let mut rows = entries.clone();
        rows.sort_by(|a, b| a.file.cmp(&b.file).then(a.line_number.cmp(&b.line_number)));
        for entry in &rows {
            let kind = entry
                .taxonomy
                .as_ref()
                .map(|t| t.kind.as_str())
                .unwrap_or("?");
            let ignored = if entry.is_ignored { " [ignored]" } else { "" };
            eprintln!(
                "[audit-test-taxonomy by-cell]   {}::{} (kind={}){}",
                entry.file.display(),
                entry.name,
                kind,
                ignored
            );
        }
    }
}

/// Binary entry point — `cargo xtask audit-test-taxonomy
/// [--by-cell] [--exclude-flake-tolerated]`.
///
/// Foundation contract (preserved from P3.3.14a): returns 0 on
/// success (regardless of annotation coverage); returns 2 on
/// infrastructure failure (unreadable workspace root, IO error).
/// Consumer card P3.3.14b elevates the contract to ship-gate
/// semantics via `audit-mechanism-witness --strict`.
///
/// P3.3.14c extension: when `--by-cell` is passed, the audit
/// additionally emits the cell -> tests cross-index after the
/// standard report.
///
/// **P3.3.14d extension.** When `--exclude-flake-tolerated` is
/// passed, every `kind=flake-tolerated` annotated test is removed
/// from the report BEFORE summary + `--by-cell` emission. The flag
/// composes orthogonally with `--by-cell`: under both flags the
/// emitted cell -> tests cross-index excludes quarantined tests.
/// The exit-code contract is unchanged.
///
/// **Flake-quarantine ship-gate semantics.** The flag is the
/// shared definition of "quarantined" that downstream consumers
/// (CI step at `.github/workflows/ci.yml`, `audit-mechanism-witness
/// --strict`, future `audit-test-matrix`) all route through. Per
/// STAFF_GUIDE §4 AP#18 BINDING.
pub fn run(args: &[String]) -> i32 {
    let by_cell = args.iter().any(|a| a == "--by-cell");
    let exclude_flake = args.iter().any(|a| a == "--exclude-flake-tolerated");
    let help = args.iter().any(|a| a == "-h" || a == "--help");
    if help {
        eprintln!(
            "usage: cargo xtask audit-test-taxonomy [--by-cell] [--exclude-flake-tolerated]\n\
             \n\
             Enumerates every #[test] / #[tokio::test] in the workspace and\n\
             reports its SEAM-TEST-TAXONOMY annotation (if any).\n\
             \n\
             Flags:\n\
               --by-cell                  Additionally emit the cell -> tests cross-index\n\
                                          (per P3.3.14c per-test cell mapping).\n\
               --exclude-flake-tolerated  Quarantine kind=flake-tolerated tests — remove\n\
                                          them from the annotated bucket before reporting\n\
                                          (per P3.3.14d flake-quarantine + AP#18 BINDING).\n\
               -h, --help                 Show this message."
        );
        return 0;
    }
    let root = resolve_workspace_root();
    eprintln!("[audit-test-taxonomy] workspace root: {}", root.display());
    match enumerate_tests(&root) {
        Ok(report) => {
            let effective = if exclude_flake {
                eprintln!(
                    "[audit-test-taxonomy] --exclude-flake-tolerated: quarantining kind=flake-tolerated tests (per P3.3.14d + AP#18)"
                );
                filter_excluding_flake_tolerated(&report)
            } else {
                report
            };
            print_report(&effective);
            let ship_gate_per_crate = build_ship_gate_per_crate(&effective);
            print_ship_gate_per_crate(&ship_gate_per_crate);
            if by_cell {
                let index = build_cell_index(&effective);
                print_report_by_cell(&index);
            }
            0
        }
        Err(e) => {
            eprintln!("[audit-test-taxonomy] tool error: {e}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_minimal_taxonomy() {
        let line = "// SEAM-TEST-TAXONOMY: cell=D7 × L5; mechanism=theme cascade reaches pixel";
        let tax = parse_taxonomy_comment(line).expect("parse");
        assert_eq!(tax.cell, "D7 × L5");
        assert_eq!(tax.kind, TestKind::MechanismWitness);
        assert_eq!(tax.mechanism, "theme cascade reaches pixel");
    }

    #[test]
    fn parse_with_explicit_kind() {
        let line = "// SEAM-TEST-TAXONOMY: cell=D14 × L0; kind=ship-gate; mechanism=audit returns 1 on findings";
        let tax = parse_taxonomy_comment(line).expect("parse");
        assert_eq!(tax.cell, "D14 × L0");
        assert_eq!(tax.kind, TestKind::ShipGate);
        assert_eq!(tax.mechanism, "audit returns 1 on findings");
    }

    #[test]
    fn parse_with_diagnostic_kind() {
        let line = "// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=diagnostic; mechanism=panic if dark default leaks";
        let tax = parse_taxonomy_comment(line).expect("parse");
        assert_eq!(tax.kind, TestKind::Diagnostic);
    }

    #[test]
    fn parse_with_flake_tolerated_kind() {
        let line = "// SEAM-TEST-TAXONOMY: cell=D10 × L7; kind=flake-tolerated; mechanism=NSAppearance KVO race window";
        let tax = parse_taxonomy_comment(line).expect("parse");
        assert_eq!(tax.kind, TestKind::FlakeTolerated);
    }

    #[test]
    fn parse_kind_underscore_form_accepted() {
        // Per TestKind::parse — `_` and `-` are interchangeable.
        let line = "// SEAM-TEST-TAXONOMY: cell=Dx × Ly; kind=mechanism_witness; mechanism=m";
        let tax = parse_taxonomy_comment(line).expect("parse");
        assert_eq!(tax.kind, TestKind::MechanismWitness);
    }

    #[test]
    fn parse_kind_case_insensitive() {
        let line = "// SEAM-TEST-TAXONOMY: cell=Dx × Ly; kind=Ship-Gate; mechanism=m";
        let tax = parse_taxonomy_comment(line).expect("parse");
        assert_eq!(tax.kind, TestKind::ShipGate);
    }

    /// P4.27c-1 cold verifier ae4ea02a95e66c0b6 (2026-05-20) regression
    /// witness: pre-fix the `?` short-circuit in `parse_taxonomy_comment`
    /// dropped the entire annotation when any `;`-separated segment
    /// lacked an `=` sign. P4.27b's 3 ship-gate annotations contained
    /// natural-language segments like
    /// `D9 BINDING witnessed by light vs dark golden divergence` —
    /// these caused the audit's per-crate ship-gate count to
    /// under-report by 3. This test pins the post-fix behavior:
    /// natural-language segments are SKIPPED, and required structural
    /// segments (cell, mechanism, kind) are still parsed.
    ///
    /// Pre-fix this test returns `None`; post-fix it returns a
    /// properly-classified ship-gate Taxonomy.
    #[test]
    fn parse_skips_natural_language_segments_without_equals() {
        let line = "// SEAM-TEST-TAXONOMY: cell=D9 × L4; D9 BINDING witnessed by light vs dark golden divergence; kind=ship-gate; mechanism=event log pane renders subscriber ring; ap19_promoted_in=P4.27b";
        let tax =
            parse_taxonomy_comment(line).expect("parse — fix skips natural-language segments");
        assert_eq!(tax.cell, "D9 × L4");
        assert_eq!(tax.kind, TestKind::ShipGate);
        assert_eq!(tax.mechanism, "event log pane renders subscriber ring");
    }

    /// P4.27c-1 cold verifier ae4ea02a95e66c0b6 (2026-05-20):
    /// confirms the parser still rejects annotations missing
    /// REQUIRED structural segments (cell / mechanism). The fix
    /// only relaxes the per-segment `?`; the outer `cell?` and
    /// `mechanism?` on the `Taxonomy` construction still gate.
    #[test]
    fn parse_still_rejects_missing_required_segments() {
        // missing `mechanism=`
        let line = "// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=ship-gate; natural language only";
        assert!(
            parse_taxonomy_comment(line).is_none(),
            "must reject — mechanism required"
        );

        // missing `cell=`
        let line = "// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=does work; natural language";
        assert!(
            parse_taxonomy_comment(line).is_none(),
            "must reject — cell required"
        );
    }

    #[test]
    fn parse_missing_marker_returns_none() {
        let line = "// not a taxonomy: cell=D1 × L1; mechanism=m";
        assert!(parse_taxonomy_comment(line).is_none());
    }

    #[test]
    fn parse_missing_cell_returns_none() {
        let line = "// SEAM-TEST-TAXONOMY: mechanism=missing cell";
        assert!(parse_taxonomy_comment(line).is_none());
    }

    #[test]
    fn parse_missing_mechanism_returns_none() {
        let line = "// SEAM-TEST-TAXONOMY: cell=D1 × L1";
        assert!(parse_taxonomy_comment(line).is_none());
    }

    #[test]
    fn parse_unknown_kind_returns_none() {
        let line = "// SEAM-TEST-TAXONOMY: cell=Dx × Ly; kind=wibbly; mechanism=m";
        assert!(parse_taxonomy_comment(line).is_none());
    }

    #[test]
    fn parse_indented_comment_accepted() {
        let line = "        // SEAM-TEST-TAXONOMY: cell=D1 × L1; mechanism=m";
        assert!(parse_taxonomy_comment(line).is_some());
    }

    #[test]
    fn parse_trims_internal_whitespace() {
        let line = "// SEAM-TEST-TAXONOMY:   cell  =  D1 × L1  ;  mechanism  =  m  ";
        let tax = parse_taxonomy_comment(line).expect("parse");
        assert_eq!(tax.cell, "D1 × L1");
        assert_eq!(tax.mechanism, "m");
    }

    #[test]
    fn parse_unknown_segment_ignored() {
        let line = "// SEAM-TEST-TAXONOMY: cell=D1 × L1; futureflag=x; mechanism=m";
        let tax = parse_taxonomy_comment(line).expect("parse");
        assert_eq!(tax.cell, "D1 × L1");
        assert_eq!(tax.mechanism, "m");
    }

    #[test]
    fn test_kind_round_trip() {
        for kind in [
            TestKind::MechanismWitness,
            TestKind::ShipGate,
            TestKind::Diagnostic,
            TestKind::FlakeTolerated,
        ] {
            assert_eq!(TestKind::parse(kind.as_str()), Some(kind));
        }
    }

    #[test]
    fn enumerate_file_finds_annotated_test() {
        let tmp =
            std::env::temp_dir().join(format!("audit_test_taxonomy_t1_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        let body = "\
// SEAM-TEST-TAXONOMY: cell=D7 × L5; mechanism=theme cascade
#[test]
fn seam_d7_l5_dark_mode_per_widget_cascade() {
    assert!(true);
}
";
        fs::write(&file, body).unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        assert_eq!(entries.len(), 1);
        let e = &entries[0];
        assert_eq!(e.name, "seam_d7_l5_dark_mode_per_widget_cascade");
        let tax = e.taxonomy.as_ref().expect("taxonomy");
        assert_eq!(tax.cell, "D7 × L5");
        assert_eq!(tax.kind, TestKind::MechanismWitness);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn enumerate_file_finds_unannotated_test() {
        let tmp =
            std::env::temp_dir().join(format!("audit_test_taxonomy_t2_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        let body = "\
#[test]
fn lonely_test_without_taxonomy() {
    assert!(true);
}
";
        fs::write(&file, body).unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].taxonomy.is_none());
        assert_eq!(entries[0].name, "lonely_test_without_taxonomy");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn enumerate_file_skips_attributes_between_comment_and_fn() {
        let tmp =
            std::env::temp_dir().join(format!("audit_test_taxonomy_t3_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        let body = "\
// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=ship-gate; mechanism=NSApp construction
#[test]
#[ignore = \"requires macOS NSApp\"]
#[cfg(target_os = \"macos\")]
fn nsapp_construction_panic_name() {
    panic!();
}
";
        fs::write(&file, body).unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        assert_eq!(entries.len(), 1);
        let e = &entries[0];
        assert!(e.is_ignored);
        let tax = e.taxonomy.as_ref().expect("taxonomy");
        assert_eq!(tax.kind, TestKind::ShipGate);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn enumerate_file_blank_line_breaks_comment_block() {
        let tmp =
            std::env::temp_dir().join(format!("audit_test_taxonomy_t4_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        // Blank line between the taxonomy comment and the #[test]
        // attribute MUST break the contiguous block — the test is
        // reported as unannotated.
        let body = "\
// SEAM-TEST-TAXONOMY: cell=D1 × L1; mechanism=stale comment

#[test]
fn test_separated_from_taxonomy_by_blank_line() {
    assert!(true);
}
";
        fs::write(&file, body).unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].taxonomy.is_none());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn enumerate_file_handles_tokio_test() {
        let tmp =
            std::env::temp_dir().join(format!("audit_test_taxonomy_t5_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        let body = "\
// SEAM-TEST-TAXONOMY: cell=D10 × L7; kind=flake-tolerated; mechanism=KVO race
#[tokio::test]
async fn kvo_race_window() {}
";
        fs::write(&file, body).unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "kvo_race_window");
        let tax = entries[0].taxonomy.as_ref().expect("taxonomy");
        assert_eq!(tax.kind, TestKind::FlakeTolerated);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn enumerate_file_multiple_tests_in_one_file() {
        let tmp =
            std::env::temp_dir().join(format!("audit_test_taxonomy_t6_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        let body = "\
// SEAM-TEST-TAXONOMY: cell=Da × Lx; mechanism=first
#[test]
fn first() {}

#[test]
fn second_unannotated() {}

// SEAM-TEST-TAXONOMY: cell=Db × Ly; kind=diagnostic; mechanism=third
#[test]
fn third() {}
";
        fs::write(&file, body).unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        assert_eq!(entries.len(), 3);
        assert!(entries[0].taxonomy.is_some());
        assert!(entries[1].taxonomy.is_none());
        assert!(entries[2].taxonomy.is_some());
        assert_eq!(
            entries[2].taxonomy.as_ref().unwrap().kind,
            TestKind::Diagnostic
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn enumerate_file_pub_async_fn_signature_accepted() {
        let tmp =
            std::env::temp_dir().join(format!("audit_test_taxonomy_t7_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        let body = "\
// SEAM-TEST-TAXONOMY: cell=D1 × L1; mechanism=async pub
#[test]
pub async fn pub_async_test() {}
";
        fs::write(&file, body).unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "pub_async_test");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn report_total_and_fully_annotated() {
        let mut report = AuditReport::default();
        assert_eq!(report.total(), 0);
        assert!(report.fully_annotated());

        let entry = TestEntry {
            file: PathBuf::from("dummy.rs"),
            line_number: 1,
            name: "dummy".into(),
            is_ignored: false,
            taxonomy: Some(Taxonomy {
                cell: "Dx × Ly".into(),
                kind: TestKind::MechanismWitness,
                mechanism: "m".into(),
            }),
        };
        report.annotated.push(entry.clone());
        assert_eq!(report.total(), 1);
        assert!(report.fully_annotated());

        let mut unann = entry;
        unann.taxonomy = None;
        report.unannotated.push(unann);
        assert_eq!(report.total(), 2);
        assert!(!report.fully_annotated());
    }

    // ─────────────────────────────────────────────────────────────────
    // P3.3.14b fixture-scope filter regression tests.
    //
    // The foundation P3.3.14a audit reported 6 false-positive
    // "annotated" tests inside `audit_test_taxonomy.rs`'s own
    // multi-line string fixtures. P3.3.14b's fixture-scope filter
    // (via [`line_starts_in_string_literal`]) skips `#[test]` tokens
    // that appear inside `"..."` / `r#"..."#` literals.
    // ─────────────────────────────────────────────────────────────────

    #[test]
    fn fixture_skip_test_inside_double_quoted_string() {
        let tmp =
            std::env::temp_dir().join(format!("audit_test_taxonomy_t8_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        // The outer test is real; the embedded fixture inside the
        // string literal IS NOT a real test (despite containing the
        // `#[test]` token after a `\n` newline in the literal).
        let body = "\
#[test]
fn outer_real_test() {
    let body = \"// SEAM-TEST-TAXONOMY: cell=Dx × Ly; mechanism=m\\n#[test]\\nfn embedded_fixture() {}\";
    let _ = body;
}
";
        fs::write(&file, body).unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        // Only the outer real test should be enumerated. The
        // `embedded_fixture` token inside the double-quoted string
        // must be skipped by the fixture-scope filter.
        assert_eq!(entries.len(), 1, "got entries: {entries:?}");
        assert_eq!(entries[0].name, "outer_real_test");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fixture_skip_test_inside_multiline_string_literal() {
        let tmp =
            std::env::temp_dir().join(format!("audit_test_taxonomy_t9_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        // Multi-line string literal with embedded SEAM-TEST-TAXONOMY +
        // `#[test]` — the canonical 14a self-fixture shape that
        // produced the 6 false positives.
        let body = "\
fn make_fixture() -> &'static str {
    \"// SEAM-TEST-TAXONOMY: cell=Dx × Ly; mechanism=m
#[test]
fn embedded_in_fixture() {}\"
}

#[test]
fn real_outer_test() {}
";
        fs::write(&file, body).unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        assert_eq!(entries.len(), 1, "got entries: {entries:?}");
        assert_eq!(entries[0].name, "real_outer_test");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fixture_skip_test_inside_raw_string_literal() {
        let tmp =
            std::env::temp_dir().join(format!("audit_test_taxonomy_t10_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        let body = "\
fn raw_fixture() -> &'static str {
    r#\"#[test]
fn raw_embedded() {}\"#
}

#[test]
fn outer_test_alongside_raw() {}
";
        fs::write(&file, body).unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        assert_eq!(entries.len(), 1, "got entries: {entries:?}");
        assert_eq!(entries[0].name, "outer_test_alongside_raw");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn line_starts_in_string_literal_basic() {
        let source = "fn foo() {}\nlet x = \"hello\";\n";
        let state = line_starts_in_string_literal(source);
        assert_eq!(state.len(), 2);
        assert!(!state[0]);
        assert!(!state[1]);
    }

    #[test]
    fn line_starts_in_string_literal_multiline_in_string() {
        let source = "let body = \"first line\nsecond line\nthird\";\nfn after() {}\n";
        let state = line_starts_in_string_literal(source);
        assert_eq!(state.len(), 4);
        assert!(!state[0]);
        assert!(state[1], "line 1 should begin inside the string literal");
        assert!(state[2], "line 2 should begin inside the string literal");
        assert!(
            !state[3],
            "line 3 (after closing quote) should be outside the string"
        );
    }

    #[test]
    fn line_starts_in_string_literal_raw_string_spans_lines() {
        let source = "let body = r#\"line a\nline b\"#;\nfn after() {}\n";
        let state = line_starts_in_string_literal(source);
        assert_eq!(state.len(), 3);
        assert!(!state[0]);
        assert!(state[1], "inside raw string");
        assert!(!state[2], "after raw string close");
    }

    #[test]
    fn line_starts_in_string_literal_line_comment_with_quote() {
        // `"` inside a `//` comment must NOT open a string literal.
        let source = "// this has a stray \" but should not open a string\nfn after() {}\n";
        let state = line_starts_in_string_literal(source);
        assert_eq!(state.len(), 2);
        assert!(!state[0]);
        assert!(!state[1]);
    }

    #[test]
    fn line_starts_in_string_literal_escaped_quote() {
        let source = "let s = \"contains \\\" escaped\";\nfn after() {}\n";
        let state = line_starts_in_string_literal(source);
        assert_eq!(state.len(), 2);
        assert!(!state[0]);
        assert!(!state[1]);
    }

    #[test]
    fn fixture_scope_filter_self_audit_clean() {
        // Bind the AP#11 forward-obligation contract: running the
        // foundation enumeration over `audit_test_taxonomy.rs` itself
        // must NOT report the embedded *string-literal fixtures* as
        // "annotated" tests. **Legitimate annotations on real unit
        // tests** (P3.3.14d added 6 D14 × L0 ship-gate witnesses for
        // `filter_excluding_flake_tolerated`) ARE expected to surface.
        //
        // Contract: every TestEntry the enumerator returns from this
        // file must point to a REAL function defined in `mod tests`
        // — fixture leakage would manifest as an entry whose name
        // matches one of the fixtures' inline `fn` identifiers (e.g.
        // `t`, `fixture_test_*`) that are NOT real unit-test
        // functions at the module level. The structural witness is
        // looser than "no annotations" but tighter than "no entries":
        // every reported entry's name must be unique within the
        // returned vector (every real test function has a unique
        // identifier; fixture leakage typically produces duplicates
        // of common short identifiers `t` / `f` / `test_foo`).
        let workspace = resolve_workspace_root();
        let this_file = workspace.join("xtask/src/audit_test_taxonomy.rs");
        if !this_file.is_file() {
            // Unusual environment; do not fail the test on path drift.
            return;
        }
        let entries = enumerate_file(&workspace, &this_file).unwrap();
        let mut seen = std::collections::HashSet::new();
        for entry in &entries {
            assert!(
                seen.insert(entry.name.clone()),
                "duplicate test entry name `{}` (line {}) suggests fixture leakage in audit_test_taxonomy.rs",
                entry.name,
                entry.line_number
            );
        }
        // Additional belt-and-braces: assert there is no entry whose
        // name is exactly `t` (the canonical fixture-test identifier
        // used inside string-literal fixtures in this file's tests).
        for entry in &entries {
            assert!(
                entry.name != "t",
                "fixture-scope leakage: enumerated a function named `t` (line {}) — that identifier exists only inside string-literal fixtures",
                entry.line_number
            );
        }
    }

    #[test]
    fn resolve_workspace_root_finds_cargo_toml() {
        let root = resolve_workspace_root();
        assert!(
            root.join("Cargo.toml").is_file(),
            "expected workspace root to contain Cargo.toml; got {}",
            root.display()
        );
        assert!(
            root.join("xtask").is_dir(),
            "expected workspace root to contain xtask/; got {}",
            root.display()
        );
    }

    // ─────────────────────────────────────────────────────────────────
    // P3.3.14c — build_cell_index + print_report_by_cell tests
    // ─────────────────────────────────────────────────────────────────

    fn synth_entry(file: &str, line: usize, name: &str, cell: &str, kind: TestKind) -> TestEntry {
        TestEntry {
            file: PathBuf::from(file),
            line_number: line,
            name: name.to_string(),
            is_ignored: false,
            taxonomy: Some(Taxonomy {
                cell: cell.to_string(),
                kind,
                mechanism: "synthetic mechanism".to_string(),
            }),
        }
    }

    #[test]
    fn build_cell_index_groups_by_cell_string() {
        let report = AuditReport {
            annotated: vec![
                synth_entry("a.rs", 10, "test_a", "D7 × L5", TestKind::MechanismWitness),
                synth_entry("b.rs", 20, "test_b", "D7 × L5", TestKind::ShipGate),
                synth_entry("c.rs", 30, "test_c", "D1 × L1", TestKind::MechanismWitness),
            ],
            unannotated: vec![],
            files_scanned: 3,
        };
        let index = build_cell_index(&report);
        assert_eq!(index.len(), 2, "two distinct cells expected");
        assert_eq!(index.get("D7 × L5").map(|v| v.len()), Some(2));
        assert_eq!(index.get("D1 × L1").map(|v| v.len()), Some(1));
    }

    #[test]
    fn build_cell_index_skips_unannotated_entries() {
        let mut entry = synth_entry("a.rs", 10, "test_a", "D2 × L7", TestKind::MechanismWitness);
        entry.taxonomy = None; // simulate unannotated in the wrong bucket
        let report = AuditReport {
            annotated: vec![entry], // intentionally placed in `annotated` bucket
            unannotated: vec![],
            files_scanned: 1,
        };
        let index = build_cell_index(&report);
        assert!(
            index.is_empty(),
            "entries with no parsed taxonomy must NOT contribute to the index"
        );
    }

    #[test]
    fn build_cell_index_orders_keys_btreemap_alphabetic() {
        let report = AuditReport {
            annotated: vec![
                synth_entry("z.rs", 1, "z", "D2 × L7", TestKind::MechanismWitness),
                synth_entry("a.rs", 2, "a", "D1 × L1", TestKind::MechanismWitness),
                synth_entry("m.rs", 3, "m", "D14 × L3", TestKind::Diagnostic),
            ],
            unannotated: vec![],
            files_scanned: 3,
        };
        let index = build_cell_index(&report);
        let keys: Vec<&String> = index.keys().collect();
        // BTreeMap orders by String — lexicographic; "D1" < "D14" < "D2"
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[0], "D1 × L1");
        assert_eq!(keys[1], "D14 × L3");
        assert_eq!(keys[2], "D2 × L7");
    }

    #[test]
    fn build_cell_index_orders_entries_by_file_then_line() {
        let report = AuditReport {
            annotated: vec![
                synth_entry(
                    "b.rs",
                    5,
                    "second_in_b",
                    "D7 × L4",
                    TestKind::MechanismWitness,
                ),
                synth_entry(
                    "a.rs",
                    30,
                    "later_in_a",
                    "D7 × L4",
                    TestKind::MechanismWitness,
                ),
                synth_entry(
                    "a.rs",
                    10,
                    "early_in_a",
                    "D7 × L4",
                    TestKind::MechanismWitness,
                ),
            ],
            unannotated: vec![],
            files_scanned: 2,
        };
        let index = build_cell_index(&report);
        let bucket = index.get("D7 × L4").expect("bucket");
        // build_cell_index preserves insertion order; print_report_by_cell
        // re-sorts (file, line) — verify the print_report_by_cell sort
        // shape by replicating it here.
        let mut sorted = bucket.clone();
        sorted.sort_by(|a, b| a.file.cmp(&b.file).then(a.line_number.cmp(&b.line_number)));
        assert_eq!(sorted[0].name, "early_in_a");
        assert_eq!(sorted[1].name, "later_in_a");
        assert_eq!(sorted[2].name, "second_in_b");
    }

    // ─────────────────────────────────────────────────────────────────
    // P3.3.14d — filter_excluding_flake_tolerated tests
    // ─────────────────────────────────────────────────────────────────

    // SEAM-TEST-TAXONOMY: cell=D14 × L0; kind=ship-gate; mechanism=filter removes kind=flake-tolerated entries from annotated bucket
    #[test]
    fn filter_excluding_flake_tolerated_removes_flake_entries() {
        let report = AuditReport {
            annotated: vec![
                synth_entry("a.rs", 10, "test_a", "D7 × L5", TestKind::MechanismWitness),
                synth_entry("b.rs", 20, "test_b", "D10 × L7", TestKind::FlakeTolerated),
                synth_entry("c.rs", 30, "test_c", "D14 × L0", TestKind::ShipGate),
                synth_entry("d.rs", 40, "test_d", "D10 × L7", TestKind::FlakeTolerated),
                synth_entry("e.rs", 50, "test_e", "D3 × L5", TestKind::Diagnostic),
            ],
            unannotated: vec![],
            files_scanned: 5,
        };
        let filtered = filter_excluding_flake_tolerated(&report);
        assert_eq!(
            filtered.annotated.len(),
            3,
            "two flake-tolerated entries should have been removed"
        );
        let names: Vec<&str> = filtered.annotated.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["test_a", "test_c", "test_e"]);
        // No surviving flake-tolerated entries.
        for entry in &filtered.annotated {
            let kind = entry.taxonomy.as_ref().unwrap().kind;
            assert_ne!(kind, TestKind::FlakeTolerated);
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L0; kind=ship-gate; mechanism=filter preserves unannotated bucket + files_scanned counter
    #[test]
    fn filter_excluding_flake_tolerated_preserves_unannotated_and_files_scanned() {
        let unannotated_entry = TestEntry {
            file: PathBuf::from("unann.rs"),
            line_number: 7,
            name: "no_taxonomy".to_string(),
            is_ignored: false,
            taxonomy: None,
        };
        let report = AuditReport {
            annotated: vec![synth_entry(
                "a.rs",
                10,
                "test_a",
                "D7 × L5",
                TestKind::FlakeTolerated,
            )],
            unannotated: vec![unannotated_entry.clone()],
            files_scanned: 42,
        };
        let filtered = filter_excluding_flake_tolerated(&report);
        assert!(filtered.annotated.is_empty());
        assert_eq!(filtered.unannotated.len(), 1);
        assert_eq!(filtered.unannotated[0].name, "no_taxonomy");
        assert_eq!(filtered.files_scanned, 42);
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L0; kind=ship-gate; mechanism=filter is idempotent under repeated application
    #[test]
    fn filter_excluding_flake_tolerated_is_idempotent() {
        let report = AuditReport {
            annotated: vec![
                synth_entry("a.rs", 10, "test_a", "D7 × L5", TestKind::MechanismWitness),
                synth_entry("b.rs", 20, "test_b", "D10 × L7", TestKind::FlakeTolerated),
            ],
            unannotated: vec![],
            files_scanned: 2,
        };
        let once = filter_excluding_flake_tolerated(&report);
        let twice = filter_excluding_flake_tolerated(&once);
        assert_eq!(once.annotated.len(), twice.annotated.len());
        assert_eq!(once.annotated[0].name, twice.annotated[0].name);
        assert_eq!(once.files_scanned, twice.files_scanned);
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L0; kind=ship-gate; mechanism=filter composes with build_cell_index — cross-index excludes quarantined cells
    #[test]
    fn filter_excluding_flake_tolerated_composes_with_build_cell_index() {
        let report = AuditReport {
            annotated: vec![
                synth_entry("a.rs", 10, "test_a", "D7 × L5", TestKind::MechanismWitness),
                synth_entry("b.rs", 20, "test_b", "D10 × L7", TestKind::FlakeTolerated),
                synth_entry("c.rs", 30, "test_c", "D10 × L7", TestKind::FlakeTolerated),
            ],
            unannotated: vec![],
            files_scanned: 3,
        };
        // Unfiltered cell index contains BOTH cells.
        let unfiltered_index = build_cell_index(&report);
        assert_eq!(unfiltered_index.len(), 2);
        assert!(unfiltered_index.contains_key("D10 × L7"));
        // Filtered cell index drops the D10 × L7 cell entirely because
        // all its annotated tests were flake-tolerated.
        let filtered = filter_excluding_flake_tolerated(&report);
        let filtered_index = build_cell_index(&filtered);
        assert_eq!(filtered_index.len(), 1);
        assert!(filtered_index.contains_key("D7 × L5"));
        assert!(!filtered_index.contains_key("D10 × L7"));
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L0; kind=ship-gate; mechanism=filter on empty input is empty
    #[test]
    fn filter_excluding_flake_tolerated_on_empty_input_is_empty() {
        let report = AuditReport::default();
        let filtered = filter_excluding_flake_tolerated(&report);
        assert!(filtered.annotated.is_empty());
        assert!(filtered.unannotated.is_empty());
        assert_eq!(filtered.files_scanned, 0);
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L0; kind=ship-gate; mechanism=filter on all-flake input clears annotated bucket
    #[test]
    fn filter_excluding_flake_tolerated_all_flake_input_yields_empty_annotated() {
        let report = AuditReport {
            annotated: vec![
                synth_entry("a.rs", 10, "test_a", "D10 × L7", TestKind::FlakeTolerated),
                synth_entry("b.rs", 20, "test_b", "D10 × L7", TestKind::FlakeTolerated),
                synth_entry("c.rs", 30, "test_c", "D14 × L0", TestKind::FlakeTolerated),
            ],
            unannotated: vec![],
            files_scanned: 3,
        };
        let filtered = filter_excluding_flake_tolerated(&report);
        assert!(filtered.annotated.is_empty());
        assert_eq!(filtered.files_scanned, 3);
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L0; kind=ship-gate; mechanism=build_ship_gate_per_crate keys by crates/<name> prefix for crates entries and only counts ShipGate kind
    #[test]
    fn ship_gate_per_crate_keys_by_crate_name_and_filters_kind() {
        let report = AuditReport {
            annotated: vec![
                synth_entry(
                    "crates/openapp-devtools/tests/a.rs",
                    10,
                    "ship_a",
                    "D8 × L1",
                    TestKind::ShipGate,
                ),
                synth_entry(
                    "crates/openapp-devtools/tests/b.rs",
                    10,
                    "ship_b",
                    "D8 × L1",
                    TestKind::ShipGate,
                ),
                synth_entry(
                    "crates/openapp-devtools/src/lib.rs",
                    20,
                    "mech_only",
                    "D8 × L0",
                    TestKind::MechanismWitness,
                ),
                // Windows-port Wave 0 (dev-03): a native-Windows spelling must
                // bucket to the same crate, never to "other".
                synth_entry(
                    r"crates\openapp-devtools\tests\c.rs",
                    10,
                    "ship_c",
                    "D8 × L1",
                    TestKind::ShipGate,
                ),
                synth_entry(
                    "tests/v23_x.rs",
                    30,
                    "ship_x",
                    "D8 × L8",
                    TestKind::ShipGate,
                ),
                synth_entry(
                    "xtask/src/foo.rs",
                    40,
                    "diag",
                    "D14 × L0",
                    TestKind::Diagnostic,
                ),
            ],
            unannotated: vec![],
            files_scanned: 6,
        };
        let counts = build_ship_gate_per_crate(&report);
        // openapp-devtools has 2 ship-gates (the src mechanism-witness
        // is filtered out; the tests/ + src/ both key to the same
        // crate-prefix when ship-gate).
        assert_eq!(counts.get("crates/openapp-devtools"), Some(&3));
        assert_eq!(counts.get("other"), None);
        assert_eq!(counts.get("tests"), Some(&1));
        // xtask diag isn't a ship-gate so doesn't appear.
        assert_eq!(counts.get("xtask"), None);
        assert_eq!(counts.len(), 2);
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L0; kind=ship-gate; mechanism=build_ship_gate_per_crate returns empty map when no ship-gate kind tests present
    #[test]
    fn ship_gate_per_crate_empty_when_no_ship_gates() {
        let report = AuditReport {
            annotated: vec![synth_entry(
                "crates/openapp-widgets/tests/a.rs",
                10,
                "mech",
                "D7 × L5",
                TestKind::MechanismWitness,
            )],
            unannotated: vec![],
            files_scanned: 1,
        };
        let counts = build_ship_gate_per_crate(&report);
        assert!(counts.is_empty());
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=taxonomy's real parser distinguishes code tests and real line-comment annotations from nested block comments and raw strings
    #[test]
    fn w708a_taxonomy_does_not_enroll_comment_or_string_tests() {
        let tmp = std::env::temp_dir().join(format!("w708a_taxonomy_{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("sample.rs");
        fs::write(
            &file,
            r####"/* outer /* nested
#[test]
fn fake_inside_block() {}
*/ */
const NOTE: &str = r###"
// SEAM-TEST-TAXONOMY: cell=D99 × L99; kind=mechanism-witness; mechanism=fake
#[test]
fn fake_inside_string() {}
"###;
// SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=real-marker
#[test]
fn real_marker() {}
"####,
        )
        .unwrap();
        let entries = enumerate_file(&tmp, &file).unwrap();
        let _ = fs::remove_dir_all(&tmp);
        assert_eq!(
            entries.len(),
            1,
            "only a code test can enter the taxonomy roster: {entries:?}"
        );
        assert_eq!(entries[0].name, "real_marker");
        assert_eq!(entries[0].taxonomy.as_ref().unwrap().cell, "D14 × L8");
    }
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the actual source walker fails closed for an explicitly requested missing root
    #[test]
    fn w708a_source_walk_rejects_a_missing_requested_root() {
        let missing =
            std::env::temp_dir().join(format!("w708a_missing_root_{}", std::process::id()));
        assert!(!missing.exists());
        let mut files = Vec::new();
        assert!(
            collect_rs_files(&missing, &mut files).is_err(),
            "missing roots cannot become an empty passing audit"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the actual workspace taxonomy run includes a named registered todo example test that the hand-typed SCAN_ROOTS omitted
    #[test]
    #[ignore = "reads files that are not in this repository"]
    fn w708a_workspace_taxonomy_includes_a_registered_example_test() {
        let root = resolve_workspace_root();
        let file = std::path::Path::new("examples/todo/tests/p4_14_user_binary.rs");
        assert!(fs::read_to_string(root.join(file))
            .unwrap()
            .contains("fn examples_todo_build_app_compiles_with_p4_14_widgets"));
        let report = enumerate_tests(&root).unwrap();
        assert!(
            report
                .annotated
                .iter()
                .chain(&report.unannotated)
                .any(|entry| entry.file == file
                    && entry.name == "examples_todo_build_app_compiles_with_p4_14_widgets"),
            "the real registered example target disappeared from the audit roster"
        );
    }
}
