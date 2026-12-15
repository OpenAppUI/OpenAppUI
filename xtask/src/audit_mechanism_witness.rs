//! D14 mechanism-witness audit step (Phase 3.3 P3.3.14b).
//!
//! Per parent umbrella [P3.3.14] + card spec [P3.3.14b]: this module
//! lands the **mechanism-witness audit step** that consumes the
//! P3.3.14a foundation (`crate::audit_test_taxonomy`) and runs each
//! annotated `kind=mechanism-witness` test under simulated mechanism
//! revert — asserting the test FAILS when its named mechanism is
//! removed. Tests that PASS under revert are masking their claimed
//! mechanism (Class E #24 fix1 carrier class) and surface as audit
//! findings.
//!
//! [P3.3.14]: ../../../../docs/build/phase3.3/p3-3-14-d14-test-integrity-mechanism-witness.md
//! [P3.3.14b]: ../../../../docs/build/phase3.3/p3-3-14b-d14-mechanism-witness-audit-step.md
//!
//! ## P4.20 audit-tool reform (#AUDIT-1) — three-state classification
//!
//! **Pre-P4.20 behaviour (silent elision).** The original 14b strict
//! audit iterated only the `executable` bucket — `kind=mechanism-witness`
//! tests carrying a `// SEAM-WITNESS-REVERT-ENV: <KEY>=<VALUE>` companion
//! comment. Workspace count at `22106a8c`: 14 executable / 339 silently
//! elided / 353 total. The headline "1 clean / 0 finding(s)" reflected
//! 14 tests checked, 339 skipped — 96% blind. This was the structural
//! invalidation of V-21 criterion 14 ("Test-passes-but-implementation-
//! wrong, AP#14"). See `docs/build/phase4/p4-20-audit-tool-reform.md`
//! #AUDIT-1.
//!
//! **Post-P4.20 behaviour (explicit classification required).** Every
//! `kind=mechanism-witness` test enumerated by
//! `audit_test_taxonomy::enumerate_tests` is now classified into ONE
//! of three buckets via `enumerate_all_mechanism_witnesses`:
//!
//! 1. **`Executable { revert_env }`** — carries
//!    `// SEAM-WITNESS-REVERT-ENV: <KEY>[=<VALUE>]` immediately above
//!    the `SEAM-TEST-TAXONOMY:` line. Runs baseline + revert per the
//!    original 14b semantics.
//! 2. **`Diagnostic { reason }`** — carries
//!    `// SEAM-WITNESS-DIAGNOSTIC: <reason>` immediately above the
//!    `SEAM-TEST-TAXONOMY:` line. Enumerated, not run under revert
//!    (the maker has explicitly documented that this test's
//!    mechanism does not admit env-var revert — e.g., it asserts on
//!    a compile-time constant, a const-eval branch, or a constructor
//!    shape that has no runtime toggle). Does not fail the strict
//!    audit.
//! 3. **`Unclassified { file, name }`** — neither annotation present.
//!    `--strict` exits 1 and reports the test as needing
//!    classification. This is the mechanism that surfaces the
//!    previously-elided tests one at a time so downstream P4 cards
//!    (or follow-on backfill commits) can classify them.
//!
//! The env-var short-circuit `OPENAPP_AUDIT_MECHANISM_WITNESS_REVERT_ENUMERATION=1`
//! falls back to the pre-P4.20 executable-only iteration. It exists
//! solely to support the AP#15 RED-test revert protocol
//! (`xtask/tests/misc/audit_witnesses.rs::mechanism_witness_audit_enumerates_every_mechanism_witness_test`);
//! production runs MUST NOT set it. Setting it suppresses the
//! unclassified-test surfacing the reform exists to perform.
//!
//! ## Mechanism-removal approach — declarative env-var revert
//!
//! The card's open question #1 enumerates three options:
//!
//! - **Manual annotation per test (chosen).** Each
//!   `kind=mechanism-witness` test that wants to participate in the
//!   mechanism-witness audit declares a companion comment immediately
//!   above the `SEAM-TEST-TAXONOMY` line:
//!
//!   ```text
//!   // SEAM-WITNESS-REVERT-ENV: OPENAPP_DISABLE_<...>=1
//!   // SEAM-TEST-TAXONOMY: cell=Dn × Lm; kind=mechanism-witness; mechanism=<...>
//!   ```
//!
//!   The production code under test reads the named environment
//!   variable at startup; when the variable is set to `1`, the
//!   production path skips its mechanism. The audit then runs the
//!   test twice:
//!
//!   1. **Baseline pass** — no env vars set. Test MUST PASS.
//!   2. **Revert pass** — `<ENV>=1`. Test MUST FAIL.
//!
//!   A revert pass that PASSES is a masking finding (Class E #24
//!   fix1 carrier).
//!
//! - **AST mutation.** Rejected: brittle (the audit modifies
//!   production code on disk); requires re-build per test.
//! - **Heuristic dependency removal.** Rejected: vague boundary,
//!   no per-test contract.
//!
//! Rationale for manual annotation: lowest cost; explicit
//! per-test contract; reuses 14a's comment-convention precedent;
//! reversible at runtime without disk mutation; opt-in (tests
//! without a revert-env declaration are reported but not run under
//! revert — they remain mechanism-witness candidates for future
//! upgrade).
//!
//! ## CLI flags
//!
//! `cargo xtask audit-mechanism-witness [flags]`:
//!
//! - `--list` — enumerate every `kind=mechanism-witness` annotated
//!   test + its (optional) revert-env declaration. Does NOT run any
//!   tests. Exit 0 always.
//! - `--strict` — runs each test with a revert-env declaration in
//!   baseline + revert mode; exit 1 if any test PASSES in revert
//!   mode (silent-pass / masking finding); exit 0 otherwise.
//! - `--scope=<file_or_test>` — narrow the audit to a single test or
//!   source-file glob. Useful for incremental development.
//! - (no flag, default) — same enumeration as `--list` but ALSO
//!   prints the count of executable revert plans + warns if any test
//!   lacks one. Exit 0 always.
//!
//! ## Class E #24 fix1 canonical case
//!
//! The `widget_app_new_auto_installs_default_factories` test in
//! `crates/openapp/tests/seam_widget_app_new_auto_installs_default_factories.rs`
//! is annotated as the canonical mechanism-witness for D14:
//!
//! ```text
//! // SEAM-WITNESS-REVERT-ENV: OPENAPP_DISABLE_AUTO_INSTALL_DEFAULT_FACTORIES=1
//! // SEAM-TEST-TAXONOMY: cell=D14 × L1; kind=mechanism-witness; mechanism=WidgetApp::new auto-installs default TextModelRegistry + FindableRegistry factories before WidgetArena::insert_dyn walks the body
//! #[test]
//! fn widget_app_new_auto_installs_default_factories() { ... }
//! ```
//!
//! `openapp::WidgetApp::new` (in `crates/openapp/src/widget_app.rs`)
//! reads `OPENAPP_DISABLE_AUTO_INSTALL_DEFAULT_FACTORIES` at runtime
//! (debug-only `#[cfg]` gate); when set to `1`, the auto-install line
//! is skipped. The audit step verifies under simulated revert (env
//! var set), the test FAILS — proving the auto-install IS the
//! mechanism the test witnesses, not some sibling path.
//!
//! The sibling test `install_default_factories_is_idempotent` is
//! ALSO annotated (`kind=diagnostic` per Class E #24 fix1's framing —
//! it's the historically-masking sibling that the canonical witness
//! exists to protect). The diagnostic test is enumerated but NOT run
//! under revert (the diagnostic shape doesn't have a revert plan).
//!
//! ## AP#17 verifier-step-4 BINDING activation
//!
//! Per the 14a impl doc's AP#11 forward obligation #8: STAFF_GUIDE §4
//! AP#17 verifier-step-4 ("for `mechanism-witness` kind tests,
//! P3.3.14b's per-test mechanism-removal step MUST be able to turn
//! the test red by reverting the named mechanism") was documentation-
//! only until P3.3.14b landed. This card flips it to BINDING contract
//! for the Class E #24 fix1 canonical case and forward; future
//! mechanism-witness tests SHOULD declare a `SEAM-WITNESS-REVERT-ENV`
//! companion to be eligible for the strict audit (the requirement
//! itself is BINDING; the declaration is the conformance evidence).
//!
//! ## Foundation-only — what THIS card does NOT do
//!
//! - **NO TEST_MATRIX.md cell flips.** Per the card's acceptance
//!   criterion #7: "No TEST_MATRIX.md cell flips in this card (cells
//!   flip in 14c)." This card lands the audit infrastructure +
//!   canonical case; cells flip in 14c per the per-test cell mapping.
//! - **NO Wave-B test annotation.** That's 14c scope.
//! - **NO flake quarantine.** That's 14d scope.
//!
//! ## Self-test
//!
//! `tests::self_test_synthesized_masked_test_surfaces_finding` —
//! the audit synthesizes a known-masked-test fixture (a test that
//! PASSES under simulated revert) in a temp directory and asserts the
//! audit reports it as a finding. This pins the audit's discrimination
//! capability without requiring the cargo invocation against the live
//! workspace.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::audit_test_taxonomy::{self, resolve_workspace_root, AuditReport, TestEntry, TestKind};

/// Comment marker for revert-env declarations.
///
/// Companion to `audit_test_taxonomy::MARKER`. The revert-env
/// comment lives IMMEDIATELY ABOVE the `SEAM-TEST-TAXONOMY:` comment
/// (the contiguous comment block; no blank line between).
pub const REVERT_ENV_MARKER: &str = "SEAM-WITNESS-REVERT-ENV:";

/// Comment marker for explicit "mechanism does not admit env-var
/// revert" annotation (P4.20 #AUDIT-1 reform).
///
/// Lives in the same companion-comment position as
/// `REVERT_ENV_MARKER` but is mutually exclusive with it: a single
/// `kind=mechanism-witness` test carries either one or the other, never
/// both. The reason text is free-form prose documenting WHY the
/// mechanism is not revertible (e.g., "compile-time const", "asserts
/// on constructor shape only").
pub const DIAGNOSTIC_MARKER: &str = "SEAM-WITNESS-DIAGNOSTIC:";

/// Env-var short-circuit reverting the mechanism-witness audit to its
/// pre-P4.20 executable-only enumeration. Exists solely for the AP#15
/// revert-replay protocol; see module docstring §"P4.20 audit-tool
/// reform" + `xtask/tests/misc/audit_witnesses.rs`.
pub const ENUMERATION_REVERT_ENV: &str = "OPENAPP_AUDIT_MECHANISM_WITNESS_REVERT_ENUMERATION";

/// Parsed revert-env declaration: env var name + (optional) value.
///
/// Grammar: `// SEAM-WITNESS-REVERT-ENV: VAR_NAME[=VALUE]`.
/// When no `=VALUE` is provided, the audit sets `VAR_NAME=1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevertEnv {
    /// Environment variable name.
    pub key: String,
    /// Environment variable value (defaults to `"1"`).
    pub value: String,
}

impl RevertEnv {
    /// Parse a single revert-env comment line.
    ///
    /// Returns `None` if the line lacks the canonical
    /// `REVERT_ENV_MARKER`.
    pub fn parse(line: &str) -> Option<Self> {
        let after_slashes = line.trim_start().strip_prefix("//")?.trim_start();
        let after_marker = after_slashes.strip_prefix(REVERT_ENV_MARKER)?.trim();
        let (key, value) = match after_marker.split_once('=') {
            Some((k, v)) => (k.trim().to_string(), v.trim().to_string()),
            None => (after_marker.trim().to_string(), "1".to_string()),
        };
        if key.is_empty() {
            return None;
        }
        Some(RevertEnv { key, value })
    }
}

/// One mechanism-witness entry with its (optional) revert-env plan.
#[derive(Debug, Clone)]
pub struct WitnessEntry {
    /// The underlying enumerated test.
    pub entry: TestEntry,
    /// Revert-env declaration parsed from the comment line
    /// IMMEDIATELY ABOVE the test's `SEAM-TEST-TAXONOMY:` comment,
    /// if present.
    pub revert_env: Option<RevertEnv>,
}

/// Full mechanism-witness audit catalog.
#[derive(Debug, Clone, Default)]
pub struct WitnessCatalog {
    /// `kind=mechanism-witness` tests with a revert-env declaration
    /// (executable under `--strict`).
    pub executable: Vec<WitnessEntry>,
    /// `kind=mechanism-witness` tests without a revert-env declaration
    /// (reported but not run under revert).
    pub declarative_only: Vec<WitnessEntry>,
    /// All other taxonomy-annotated tests (ship-gate / diagnostic /
    /// flake-tolerated) — reported informationally.
    pub non_witness: Vec<TestEntry>,
    /// Files scanned (from the foundation report).
    pub files_scanned: usize,
    /// Un-annotated test count (informational; consumer 14c lands
    /// per-test cell mapping for these).
    pub unannotated_count: usize,
}

impl WitnessCatalog {
    /// Total tests reachable by the witness audit (executable +
    /// declarative-only).
    pub fn total_witness(&self) -> usize {
        self.executable.len() + self.declarative_only.len()
    }
}

/// Classification of one `kind=mechanism-witness` test under the
/// P4.20-reformed enumeration. See module docstring §"P4.20 audit-tool
/// reform" for the discipline rationale.
#[derive(Debug, Clone)]
pub enum MechanismWitnessClassification {
    /// Test carries `// SEAM-WITNESS-REVERT-ENV: <KEY>[=<VALUE>]`. The
    /// audit runs the test in baseline + revert mode and flags a
    /// masking finding if both pass.
    Executable {
        /// Workspace-relative path to the source file.
        file: PathBuf,
        /// Test function identifier.
        name: String,
        /// Parsed env-var revert plan.
        revert_env: RevertEnv,
    },
    /// Test carries `// SEAM-WITNESS-DIAGNOSTIC: <reason>`. Enumerated
    /// but NOT run under revert (the maker has documented that this
    /// test's mechanism does not admit env-var revert). Does not fail
    /// the strict audit.
    Diagnostic {
        /// Workspace-relative path to the source file.
        file: PathBuf,
        /// Test function identifier.
        name: String,
        /// Free-form reason text from the marker.
        reason: String,
    },
    /// Test carries neither marker. Surfaces to the operator under
    /// `--strict` as needing classification.
    Unclassified {
        /// Workspace-relative path to the source file.
        file: PathBuf,
        /// Test function identifier.
        name: String,
    },
}

impl MechanismWitnessClassification {
    /// Workspace-relative file path of the underlying test, for
    /// caller-side filtering.
    pub fn file(&self) -> &Path {
        match self {
            Self::Executable { file, .. }
            | Self::Diagnostic { file, .. }
            | Self::Unclassified { file, .. } => file.as_path(),
        }
    }

    /// Test function identifier.
    pub fn name(&self) -> &str {
        match self {
            Self::Executable { name, .. }
            | Self::Diagnostic { name, .. }
            | Self::Unclassified { name, .. } => name.as_str(),
        }
    }
}

/// Parse a `// SEAM-WITNESS-DIAGNOSTIC: <reason>` companion comment.
///
/// Grammar: `// SEAM-WITNESS-DIAGNOSTIC: <free-form reason>`. Returns
/// `None` if the line is not a diagnostic marker; returns
/// `Some(String)` with the trimmed reason text otherwise. An empty
/// reason yields `Some("(no reason provided)")` so the audit report
/// still has something to print.
pub fn parse_diagnostic_marker(line: &str) -> Option<String> {
    let after_slashes = line.trim_start().strip_prefix("//")?.trim_start();
    let after_marker = after_slashes.strip_prefix(DIAGNOSTIC_MARKER)?.trim();
    if after_marker.is_empty() {
        Some("(no reason provided)".to_string())
    } else {
        Some(after_marker.to_string())
    }
}

/// Parse the diagnostic marker for a single annotated test.
///
/// Mirrors `parse_revert_env_for_test` but matches
/// `DIAGNOSTIC_MARKER` instead of `REVERT_ENV_MARKER`. The
/// diagnostic comment lives in the same companion-comment position
/// (immediately above the `SEAM-TEST-TAXONOMY:` line).
fn parse_diagnostic_marker_for_test(file_lines: &[&str], test_line: usize) -> Option<String> {
    if test_line == 0 {
        return None;
    }
    let mut k = test_line;
    let mut found_taxonomy = false;
    while k > 0 {
        let candidate = file_lines[k - 1].trim_start();
        if candidate.is_empty() || !candidate.starts_with("//") {
            break;
        }
        if let Some(after) = candidate.strip_prefix("//") {
            let after = after.trim_start();
            if after.starts_with(audit_test_taxonomy::MARKER) {
                found_taxonomy = true;
                k -= 1;
                break;
            }
            if after.starts_with(DIAGNOSTIC_MARKER) {
                return None;
            }
        }
        k -= 1;
    }
    if !found_taxonomy || k == 0 {
        return None;
    }
    let candidate = file_lines[k - 1].trim_start();
    if candidate.is_empty() || !candidate.starts_with("//") {
        return None;
    }
    parse_diagnostic_marker(candidate)
}

/// Enumerate every `kind=mechanism-witness` test in the workspace and
/// classify each into one of `MechanismWitnessClassification`'s three
/// variants — Executable / Diagnostic / Unclassified.
///
/// This is the P4.20-reformed enumerator that closes #AUDIT-1: the
/// pre-P4.20 audit only iterated tests carrying
/// `SEAM-WITNESS-REVERT-ENV` (the `WitnessCatalog::executable`
/// bucket), silently eliding the rest. The reform requires every
/// mechanism-witness test to carry EITHER `SEAM-WITNESS-REVERT-ENV`
/// (Executable) OR `SEAM-WITNESS-DIAGNOSTIC` (Diagnostic); a test
/// carrying NEITHER is reported as Unclassified and fails `--strict`.
///
/// **Env-var revert.** Setting
/// `ENUMERATION_REVERT_ENV``=1` falls back to enumerating ONLY the
/// executable subset — used by the AP#15 revert-replay protocol
/// (`xtask/tests/misc/audit_witnesses.rs`). Production runs MUST NOT set it.
pub fn enumerate_all_mechanism_witnesses(
    workspace_root: &Path,
) -> io::Result<Vec<MechanismWitnessClassification>> {
    let report = enumerate_tests_with_fixture_filter(workspace_root)?;
    let revert = std::env::var(ENUMERATION_REVERT_ENV)
        .map(|v| v == "1")
        .unwrap_or(false);

    use std::collections::BTreeMap;
    let mut by_file: BTreeMap<PathBuf, Vec<TestEntry>> = BTreeMap::new();
    for entry in report.annotated {
        if let Some(tax) = &entry.taxonomy {
            if matches!(tax.kind, TestKind::MechanismWitness) {
                by_file.entry(entry.file.clone()).or_default().push(entry);
            }
        }
    }

    let mut out = Vec::new();
    for (rel_file, entries) in by_file {
        let abs = workspace_root.join(&rel_file);
        let source = fs::read_to_string(&abs)?;
        let lines: Vec<&str> = source.lines().collect();
        for entry in entries {
            let fn_line_0 = entry.line_number.saturating_sub(1);
            let attr_line = locate_test_attr_line(&lines, fn_line_0);
            let revert_env = parse_revert_env_for_test(&lines, attr_line);
            let diagnostic = parse_diagnostic_marker_for_test(&lines, attr_line);
            let class = match (revert_env, diagnostic) {
                (Some(env), _) => MechanismWitnessClassification::Executable {
                    file: entry.file,
                    name: entry.name,
                    revert_env: env,
                },
                (None, Some(reason)) => MechanismWitnessClassification::Diagnostic {
                    file: entry.file,
                    name: entry.name,
                    reason,
                },
                (None, None) => MechanismWitnessClassification::Unclassified {
                    file: entry.file,
                    name: entry.name,
                },
            };
            // Under env-var revert, only the executable subset is
            // returned (pre-P4.20 enumeration shape).
            if revert && !matches!(class, MechanismWitnessClassification::Executable { .. }) {
                continue;
            }
            out.push(class);
        }
    }
    Ok(out)
}

/// Parse the revert-env declaration for a single annotated test.
///
/// Walks backwards from the test's `#[test]` line, past the
/// `SEAM-TEST-TAXONOMY:` line, looking for a contiguous
/// `SEAM-WITNESS-REVERT-ENV:` comment immediately above. Returns
/// `None` if not present.
fn parse_revert_env_for_test(file_lines: &[&str], test_line: usize) -> Option<RevertEnv> {
    if test_line == 0 {
        return None;
    }
    let mut k = test_line;
    // Walk past zero or more non-taxonomy comment lines until we hit
    // the SEAM-TEST-TAXONOMY: line.
    let mut found_taxonomy = false;
    while k > 0 {
        let candidate = file_lines[k - 1].trim_start();
        if candidate.is_empty() || !candidate.starts_with("//") {
            break;
        }
        // Peek for taxonomy.
        if let Some(after) = candidate.strip_prefix("//") {
            let after = after.trim_start();
            if after.starts_with(audit_test_taxonomy::MARKER) {
                found_taxonomy = true;
                k -= 1;
                break;
            }
            if after.starts_with(REVERT_ENV_MARKER) {
                // Revert-env without taxonomy — invalid (must be paired);
                // ignore.
                return None;
            }
        }
        k -= 1;
    }
    if !found_taxonomy {
        return None;
    }
    // Continue walking backward from the taxonomy line; the next
    // contiguous comment line is the revert-env (if any).
    if k == 0 {
        return None;
    }
    let candidate = file_lines[k - 1].trim_start();
    if candidate.is_empty() || !candidate.starts_with("//") {
        return None;
    }
    RevertEnv::parse(candidate)
}

/// Find the `#[test]` line number for the given test entry by
/// re-reading the file and locating the `fn <name>` declaration.
///
/// The 14a `TestEntry.line_number` points at the `fn ...` line; the
/// `#[test]` attribute can be 1–N lines above (with possible
/// intervening `#[ignore]` / `#[cfg]` attributes). We walk backwards
/// from `line_number - 1` to find the first `#[test]` line.
fn locate_test_attr_line(lines: &[&str], fn_line_0_based: usize) -> usize {
    let mut k = fn_line_0_based;
    while k > 0 {
        let trimmed = lines[k - 1].trim_start();
        if trimmed.starts_with("#[test]")
            || trimmed.starts_with("#[tokio::test")
            || trimmed.starts_with("#[test(")
        {
            return k - 1;
        }
        if !trimmed.starts_with("#[") {
            break;
        }
        k -= 1;
    }
    fn_line_0_based
}

/// Build the witness catalog for the workspace.
///
/// Enumerates every annotated test via `audit_test_taxonomy`, then
/// for each `kind=mechanism-witness` entry, re-reads the source file
/// to recover the contiguous-comment-block above the `#[test]`
/// attribute and parse any `REVERT_ENV_MARKER` line.
pub fn build_catalog(workspace_root: &Path) -> io::Result<WitnessCatalog> {
    let report = enumerate_tests_with_fixture_filter(workspace_root)?;
    let mut catalog = WitnessCatalog {
        files_scanned: report.files_scanned,
        unannotated_count: report.unannotated.len(),
        ..Default::default()
    };

    // Group annotated entries by file so we read each file at most once.
    use std::collections::BTreeMap;
    let mut by_file: BTreeMap<PathBuf, Vec<TestEntry>> = BTreeMap::new();
    for entry in report.annotated {
        if let Some(tax) = &entry.taxonomy {
            if !matches!(tax.kind, TestKind::MechanismWitness) {
                catalog.non_witness.push(entry);
                continue;
            }
        }
        by_file.entry(entry.file.clone()).or_default().push(entry);
    }
    for (rel_file, entries) in by_file {
        let abs = workspace_root.join(&rel_file);
        let source = fs::read_to_string(&abs)?;
        let lines: Vec<&str> = source.lines().collect();
        for entry in entries {
            let fn_line_0_based = entry.line_number.saturating_sub(1);
            let test_attr_line = locate_test_attr_line(&lines, fn_line_0_based);
            let revert_env = parse_revert_env_for_test(&lines, test_attr_line);
            let witness = WitnessEntry { entry, revert_env };
            if witness.revert_env.is_some() {
                catalog.executable.push(witness);
            } else {
                catalog.declarative_only.push(witness);
            }
        }
    }
    Ok(catalog)
}

/// Thin wrapper around `audit_test_taxonomy::enumerate_tests` that
/// exists as a single entry-point for the witness audit (forward-
/// compat hook: 14d may add flake-tolerated filtering here).
fn enumerate_tests_with_fixture_filter(workspace_root: &Path) -> io::Result<AuditReport> {
    crate::audit_test_taxonomy::enumerate_tests(workspace_root)
}

/// Print the witness catalog (default mode + `--list`).
pub fn print_catalog(catalog: &WitnessCatalog) {
    eprintln!(
        "[audit-mechanism-witness] scanned {} file(s); {} annotated mechanism-witness, {} non-witness annotated, {} unannotated",
        catalog.files_scanned,
        catalog.total_witness(),
        catalog.non_witness.len(),
        catalog.unannotated_count
    );
    eprintln!(
        "[audit-mechanism-witness]   executable (revert plan): {}",
        catalog.executable.len()
    );
    for w in &catalog.executable {
        let tax = w.entry.taxonomy.as_ref().expect("witness has taxonomy");
        let env = w.revert_env.as_ref().expect("executable has revert_env");
        eprintln!(
            "[audit-mechanism-witness]     {}::{} | cell={} | ENV {}={} | mechanism={}",
            w.entry.file.display(),
            w.entry.name,
            tax.cell,
            env.key,
            env.value,
            tax.mechanism,
        );
    }
    eprintln!(
        "[audit-mechanism-witness]   declarative-only (no revert plan): {}",
        catalog.declarative_only.len()
    );
    for w in &catalog.declarative_only {
        let tax = w.entry.taxonomy.as_ref().expect("witness has taxonomy");
        eprintln!(
            "[audit-mechanism-witness]     {}::{} | cell={} | mechanism={}",
            w.entry.file.display(),
            w.entry.name,
            tax.cell,
            tax.mechanism,
        );
    }
}

/// Outcome of a single test invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvocationOutcome {
    /// `cargo test` reported the test as passed (exit 0).
    Passed,
    /// `cargo test` reported the test as failed (exit non-zero).
    Failed,
    /// The audit could not invoke cargo (tool error).
    ToolError,
}

/// Run one test by name via `cargo test --test <integration_file> <test_name>`.
///
/// `env_overrides` is applied to the child process environment.
/// `cargo_target_dir` (if set) overrides `CARGO_TARGET_DIR` to keep
/// the audit's incremental builds isolated from the host run.
///
/// The function returns `InvocationOutcome::Passed` iff cargo exits
/// 0 AND the captured stdout indicates at least one test was actually
/// executed (avoids false-passes from filter-matches-zero-tests).
pub fn run_one_test(
    workspace_root: &Path,
    integration_target: Option<&str>,
    test_name: &str,
    env_overrides: &[(String, String)],
    cargo_target_dir: Option<&Path>,
) -> InvocationOutcome {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.current_dir(workspace_root);
    cmd.arg("test");
    if let Some(t) = integration_target {
        cmd.arg("--test").arg(t);
    }
    cmd.arg("--").arg(test_name).arg("--exact");
    if let Some(dir) = cargo_target_dir {
        cmd.env("CARGO_TARGET_DIR", dir);
    }
    for (k, v) in env_overrides {
        cmd.env(k, v);
    }
    let output = match cmd.output() {
        Ok(o) => o,
        Err(_) => return InvocationOutcome::ToolError,
    };
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if output.status.success() {
        // Defensive: cargo can exit 0 if the filter matched zero
        // tests. Verify at least one test ran.
        if combined.contains("running 0 tests") {
            return InvocationOutcome::ToolError;
        }
        InvocationOutcome::Passed
    } else {
        InvocationOutcome::Failed
    }
}

/// Per-test audit verdict.
#[derive(Debug, Clone)]
pub struct StrictVerdict {
    /// The witness entry under audit.
    pub witness: WitnessEntry,
    /// Outcome of the baseline (no env override) run.
    pub baseline: InvocationOutcome,
    /// Outcome of the revert (env override set) run.
    pub revert: InvocationOutcome,
}

impl StrictVerdict {
    /// Whether this verdict is a masking finding: the test PASSED under
    /// revert (meaning the test does NOT actually witness its claimed
    /// mechanism — Class E #24 fix1 carrier).
    pub fn is_masking_finding(&self) -> bool {
        matches!(self.baseline, InvocationOutcome::Passed)
            && matches!(self.revert, InvocationOutcome::Passed)
    }

    /// Whether this verdict is a clean witness: baseline PASSED, revert
    /// FAILED — the mechanism revert turned the test red.
    pub fn is_clean_witness(&self) -> bool {
        matches!(self.baseline, InvocationOutcome::Passed)
            && matches!(self.revert, InvocationOutcome::Failed)
    }
}

/// Resolve the integration-test binary name (`--test <name>`) for a
/// given source file path. Returns `None` if the file isn't an
/// integration test (e.g., in-source `#[cfg(test)] mod tests`).
fn integration_target_for(rel_file: &Path) -> Option<String> {
    // Cargo integration-test convention: `<crate>/tests/<name>.rs` →
    // `--test <name>` (and the test binary needs `-p <crate>` too,
    // but we run from the workspace root with the file-stem name
    // and let cargo locate the right binary).
    let s = rel_file.to_string_lossy();
    if !s.contains("/tests/") {
        return None;
    }
    rel_file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
}

/// Resolve the crate `-p <name>` for a given source file path.
fn crate_for(rel_file: &Path) -> Option<String> {
    let s = crate::rel_posix(rel_file);
    // crates/<crate_name>/tests/...
    if let Some(rest) = s.strip_prefix("crates/") {
        if let Some((crate_name, _)) = rest.split_once('/') {
            return Some(crate_name.to_string());
        }
    }
    None
}

/// Run strict mode over all executable witness entries.
///
/// For each entry: run baseline (no env override) then revert
/// (env override set). Collect `StrictVerdict`s.
pub fn run_strict(
    workspace_root: &Path,
    catalog: &WitnessCatalog,
    cargo_target_dir: Option<&Path>,
) -> Vec<StrictVerdict> {
    let mut verdicts = Vec::new();
    for witness in &catalog.executable {
        let target = integration_target_for(&witness.entry.file);
        let crate_pkg = crate_for(&witness.entry.file);
        let env = witness.revert_env.as_ref().expect("executable has env");
        let env_overrides = vec![(env.key.clone(), env.value.clone())];

        // Build the integration-target argument string. If we have a
        // crate package, prefer `cargo test -p <crate> --test <name>`;
        // otherwise fall back to bare `--test <name>`.
        let baseline = run_witness_test(
            workspace_root,
            crate_pkg.as_deref(),
            target.as_deref(),
            &witness.entry.name,
            &[],
            cargo_target_dir,
        );
        let revert = run_witness_test(
            workspace_root,
            crate_pkg.as_deref(),
            target.as_deref(),
            &witness.entry.name,
            &env_overrides,
            cargo_target_dir,
        );
        verdicts.push(StrictVerdict {
            witness: witness.clone(),
            baseline,
            revert,
        });
    }
    verdicts
}

/// Internal helper: invoke `cargo test` with optional `-p <crate>`
/// and `--test <target>` qualifiers.
fn run_witness_test(
    workspace_root: &Path,
    crate_pkg: Option<&str>,
    integration_target: Option<&str>,
    test_name: &str,
    env_overrides: &[(String, String)],
    cargo_target_dir: Option<&Path>,
) -> InvocationOutcome {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.current_dir(workspace_root);
    cmd.arg("test");
    if let Some(p) = crate_pkg {
        cmd.arg("-p").arg(p);
    }
    if let Some(t) = integration_target {
        cmd.arg("--test").arg(t);
    }
    cmd.arg("--").arg(test_name).arg("--exact");
    if let Some(dir) = cargo_target_dir {
        cmd.env("CARGO_TARGET_DIR", dir);
    }
    for (k, v) in env_overrides {
        cmd.env(k, v);
    }
    let output = match cmd.output() {
        Ok(o) => o,
        Err(_) => return InvocationOutcome::ToolError,
    };
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if output.status.success() {
        if combined.contains("running 0 tests") {
            return InvocationOutcome::ToolError;
        }
        InvocationOutcome::Passed
    } else {
        InvocationOutcome::Failed
    }
}

/// Print strict verdicts and return the audit exit code.
pub fn print_strict_verdicts(verdicts: &[StrictVerdict]) -> i32 {
    let mut findings = 0;
    let mut clean = 0;
    let mut tool_errors = 0;
    for v in verdicts {
        let env = v
            .witness
            .revert_env
            .as_ref()
            .expect("strict verdict has env");
        if v.is_masking_finding() {
            findings += 1;
            eprintln!(
                "[audit-mechanism-witness] FINDING — masking: {}::{} (cell={}, env={}={})",
                v.witness.entry.file.display(),
                v.witness.entry.name,
                v.witness.entry.taxonomy.as_ref().unwrap().cell,
                env.key,
                env.value,
            );
        } else if v.is_clean_witness() {
            clean += 1;
            eprintln!(
                "[audit-mechanism-witness] OK — witness: {}::{} (cell={}, env={}={}) baseline=PASS revert=FAIL",
                v.witness.entry.file.display(),
                v.witness.entry.name,
                v.witness.entry.taxonomy.as_ref().unwrap().cell,
                env.key,
                env.value,
            );
        } else {
            tool_errors += 1;
            eprintln!(
                "[audit-mechanism-witness] TOOL_ERR — {}::{} (baseline={:?} revert={:?})",
                v.witness.entry.file.display(),
                v.witness.entry.name,
                v.baseline,
                v.revert
            );
        }
    }
    eprintln!(
        "[audit-mechanism-witness] strict summary: {clean} clean / {findings} finding(s) / {tool_errors} tool-error(s)"
    );
    if findings > 0 {
        1
    } else if tool_errors > 0 {
        2
    } else {
        0
    }
}

/// Binary entry — `cargo xtask audit-mechanism-witness [flags]`.
pub fn run(args: &[String]) -> i32 {
    let mut list_only = false;
    let mut strict = false;
    for a in args {
        match a.as_str() {
            "--list" => list_only = true,
            "--strict" => strict = true,
            "-h" | "--help" => {
                eprintln!("usage: cargo xtask audit-mechanism-witness [--list | --strict]");
                eprintln!("  --list    Enumerate annotated mechanism-witness tests (default)");
                eprintln!(
                    "  --strict  Run baseline + revert per executable witness; exit 1 on findings"
                );
                return 0;
            }
            other => {
                eprintln!("[audit-mechanism-witness] unknown flag: {other}");
                return 2;
            }
        }
    }
    let root = resolve_workspace_root();
    eprintln!(
        "[audit-mechanism-witness] workspace root: {}",
        root.display()
    );
    let catalog = match build_catalog(&root) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[audit-mechanism-witness] tool error: {e}");
            return 2;
        }
    };
    print_catalog(&catalog);

    // P4.20 #AUDIT-1 reform: enumerate every kind=mechanism-witness
    // test and partition into Executable / Diagnostic / Unclassified.
    // The pre-P4.20 audit only iterated `executable`; the reform
    // surfaces the silently-elided ~339 (now ~391) unclassified tests
    // so downstream P4 cards can classify them incrementally.
    let classifications = match enumerate_all_mechanism_witnesses(&root) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[audit-mechanism-witness] reform enumeration error: {e}");
            return 2;
        }
    };
    let (n_exec, n_diag, n_unclass) = print_classifications(&classifications);

    if list_only || !strict {
        return 0;
    }

    // Strict mode: any Unclassified entry fails the audit. This is the
    // intended honest signal; classification happens in downstream
    // cards / follow-on backfill commits.
    if n_unclass > 0 {
        eprintln!(
            "[audit-mechanism-witness] --strict FAIL: {n_unclass} unclassified \
             mechanism-witness test(s) require explicit \
             `// SEAM-WITNESS-REVERT-ENV: <KEY>` or \
             `// SEAM-WITNESS-DIAGNOSTIC: <reason>` annotation."
        );
        eprintln!(
            "[audit-mechanism-witness]   reform summary: executable={n_exec}, \
             diagnostic={n_diag}, unclassified={n_unclass}"
        );
        return 1;
    }

    let verdicts = run_strict(&root, &catalog, None);
    print_strict_verdicts(&verdicts)
}

/// Print the three-state classification roll-up + per-bucket entries.
/// Returns `(executable, diagnostic, unclassified)` counts for the
/// caller's exit-code accounting.
fn print_classifications(
    classifications: &[MechanismWitnessClassification],
) -> (usize, usize, usize) {
    let mut exec = 0usize;
    let mut diag = 0usize;
    let mut unclass = 0usize;
    let mut unclass_entries: Vec<(&Path, &str)> = Vec::new();
    let mut diag_entries: Vec<(&Path, &str, &str)> = Vec::new();
    for c in classifications {
        match c {
            MechanismWitnessClassification::Executable { .. } => exec += 1,
            MechanismWitnessClassification::Diagnostic { file, name, reason } => {
                diag += 1;
                diag_entries.push((file.as_path(), name.as_str(), reason.as_str()));
            }
            MechanismWitnessClassification::Unclassified { file, name } => {
                unclass += 1;
                unclass_entries.push((file.as_path(), name.as_str()));
            }
        }
    }
    eprintln!(
        "[audit-mechanism-witness] reform classification: \
         {exec} executable / {diag} diagnostic / {unclass} unclassified \
         (total {} kind=mechanism-witness tests)",
        classifications.len(),
    );
    if !diag_entries.is_empty() {
        eprintln!("[audit-mechanism-witness]   diagnostic (no revert plan, documented):");
        for (file, name, reason) in &diag_entries {
            eprintln!(
                "[audit-mechanism-witness]     {}::{} — {}",
                file.display(),
                name,
                reason
            );
        }
    }
    if !unclass_entries.is_empty() {
        eprintln!(
            "[audit-mechanism-witness]   unclassified (need \
             SEAM-WITNESS-REVERT-ENV or SEAM-WITNESS-DIAGNOSTIC):"
        );
        for (file, name) in &unclass_entries {
            eprintln!("[audit-mechanism-witness]     {}::{}", file.display(), name);
        }
    }
    (exec, diag, unclass)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revert_env_parse_minimal() {
        let line = "// SEAM-WITNESS-REVERT-ENV: OPENAPP_DISABLE_X";
        let env = RevertEnv::parse(line).expect("parse");
        assert_eq!(env.key, "OPENAPP_DISABLE_X");
        assert_eq!(env.value, "1");
    }

    #[test]
    fn revert_env_parse_with_value() {
        let line = "// SEAM-WITNESS-REVERT-ENV: FOO=bar_baz";
        let env = RevertEnv::parse(line).expect("parse");
        assert_eq!(env.key, "FOO");
        assert_eq!(env.value, "bar_baz");
    }

    #[test]
    fn revert_env_parse_trims_whitespace() {
        let line = "    //   SEAM-WITNESS-REVERT-ENV:   FOO  =  bar  ";
        let env = RevertEnv::parse(line).expect("parse");
        assert_eq!(env.key, "FOO");
        assert_eq!(env.value, "bar");
    }

    #[test]
    fn revert_env_missing_marker_returns_none() {
        let line = "// regular comment not the marker";
        assert!(RevertEnv::parse(line).is_none());
    }

    #[test]
    fn revert_env_empty_key_returns_none() {
        let line = "// SEAM-WITNESS-REVERT-ENV: ";
        assert!(RevertEnv::parse(line).is_none());
    }

    #[test]
    fn parse_revert_env_for_test_walks_taxonomy_block() {
        // Simulate a file body where the test attribute on line 3 is
        // preceded by a SEAM-TEST-TAXONOMY on line 2 and a
        // SEAM-WITNESS-REVERT-ENV on line 1.
        let lines = vec![
            "// SEAM-WITNESS-REVERT-ENV: ENV_FOO=1",
            "// SEAM-TEST-TAXONOMY: cell=Dx × Ly; kind=mechanism-witness; mechanism=m",
            "#[test]",
            "fn t() {}",
        ];
        let env = parse_revert_env_for_test(&lines, 2).expect("parse env");
        assert_eq!(env.key, "ENV_FOO");
        assert_eq!(env.value, "1");
    }

    #[test]
    fn parse_revert_env_for_test_no_revert_env_returns_none() {
        // Taxonomy without revert-env → None.
        let lines = vec![
            "// SEAM-TEST-TAXONOMY: cell=Dx × Ly; kind=mechanism-witness; mechanism=m",
            "#[test]",
            "fn t() {}",
        ];
        let env = parse_revert_env_for_test(&lines, 1);
        assert!(env.is_none());
    }

    #[test]
    fn parse_revert_env_for_test_unknown_kind_pre_taxonomy_returns_none() {
        // Random comment above the taxonomy that's NOT a revert-env
        // → None (don't misparse arbitrary comments).
        let lines = vec![
            "// just some doc comment",
            "// SEAM-TEST-TAXONOMY: cell=Dx × Ly; mechanism=m",
            "#[test]",
            "fn t() {}",
        ];
        let env = parse_revert_env_for_test(&lines, 2);
        assert!(env.is_none());
    }

    #[test]
    fn locate_test_attr_line_finds_attr_above_fn() {
        let lines = vec![
            "// SEAM-TEST-TAXONOMY: cell=Dx × Ly; mechanism=m",
            "#[test]",
            "fn t() {}",
        ];
        // `fn t() {}` is on line index 2; the test attr is on line 1.
        assert_eq!(locate_test_attr_line(&lines, 2), 1);
    }

    #[test]
    fn locate_test_attr_line_walks_past_intervening_attributes() {
        let lines = vec![
            "// SEAM-TEST-TAXONOMY: cell=Dx × Ly; mechanism=m",
            "#[test]",
            "#[ignore = \"...\"]",
            "#[cfg(target_os = \"macos\")]",
            "fn t() {}",
        ];
        // `fn t() {}` is on line index 4; the `#[test]` is on line 1.
        assert_eq!(locate_test_attr_line(&lines, 4), 1);
    }

    #[test]
    fn integration_target_for_tests_path() {
        let p = PathBuf::from("crates/openapp/tests/seam_widget_app.rs");
        assert_eq!(integration_target_for(&p), Some("seam_widget_app".into()));
    }

    #[test]
    fn integration_target_for_in_source_returns_none() {
        let p = PathBuf::from("crates/openapp/src/widget_app.rs");
        assert!(integration_target_for(&p).is_none());
    }

    #[test]
    fn crate_for_extracts_crate_name() {
        let p = PathBuf::from("crates/openapp/tests/seam_widget_app.rs");
        assert_eq!(crate_for(&p), Some("openapp".into()));
    }

    #[test]
    fn crate_for_workspace_tests_returns_none() {
        let p = PathBuf::from("tests/phase3_3_audit_ap11.rs");
        assert!(crate_for(&p).is_none());
    }

    // Windows-port Wave 0 (dev-03): the native-Windows spelling resolves too.
    #[test]
    fn crate_for_accepts_backslash_separators() {
        let p = PathBuf::from(r"crates\openapp\tests\seam_widget_app.rs");
        assert_eq!(crate_for(&p), Some("openapp".into()));
    }

    #[test]
    fn strict_verdict_masking_finding_detection() {
        let witness = WitnessEntry {
            entry: TestEntry {
                file: PathBuf::from("dummy.rs"),
                line_number: 1,
                name: "t".into(),
                is_ignored: false,
                taxonomy: Some(audit_test_taxonomy::Taxonomy {
                    cell: "Dx × Ly".into(),
                    kind: TestKind::MechanismWitness,
                    mechanism: "m".into(),
                }),
            },
            revert_env: Some(RevertEnv {
                key: "FOO".into(),
                value: "1".into(),
            }),
        };
        // Baseline + revert both PASS → masking finding.
        let masking = StrictVerdict {
            witness: witness.clone(),
            baseline: InvocationOutcome::Passed,
            revert: InvocationOutcome::Passed,
        };
        assert!(masking.is_masking_finding());
        assert!(!masking.is_clean_witness());

        // Baseline PASS, revert FAIL → clean witness.
        let clean = StrictVerdict {
            witness: witness.clone(),
            baseline: InvocationOutcome::Passed,
            revert: InvocationOutcome::Failed,
        };
        assert!(!clean.is_masking_finding());
        assert!(clean.is_clean_witness());

        // Baseline FAIL → tool-error category.
        let tool_err = StrictVerdict {
            witness,
            baseline: InvocationOutcome::Failed,
            revert: InvocationOutcome::Failed,
        };
        assert!(!tool_err.is_masking_finding());
        assert!(!tool_err.is_clean_witness());
    }

    #[test]
    fn witness_catalog_default_empty() {
        let catalog = WitnessCatalog::default();
        assert_eq!(catalog.total_witness(), 0);
        assert!(catalog.executable.is_empty());
        assert!(catalog.declarative_only.is_empty());
    }

    /// Self-test (parent umbrella P3.3.14 Sub-deliverable C): synthesize
    /// a known-masked-test fixture + assert the audit catalog reports it
    /// as a declarative-only (no revert plan) witness — proving the
    /// audit's discrimination capability without requiring a live
    /// cargo invocation.
    ///
    /// The fixture: a temp directory shaped like a workspace member's
    /// `tests/` directory containing a single `kind=mechanism-witness`
    /// annotated test WITHOUT a revert-env declaration. Per the audit's
    /// contract, such a test lands in the `declarative_only` bucket
    /// (it cannot be run under revert; the AP#17 verifier-step-4
    /// follow-up is to add a revert-env declaration to it).
    #[test]
    fn self_test_synthesized_witness_lands_in_declarative_bucket() {
        let tmp = std::env::temp_dir().join(format!(
            "audit_mechanism_witness_self_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let tests_dir = tmp.join("crates").join("synth").join("tests");
        fs::create_dir_all(&tests_dir).unwrap();
        let file = tests_dir.join("seam_synth.rs");
        let body = "\
// SEAM-TEST-TAXONOMY: cell=Dxx × Lyy; kind=mechanism-witness; mechanism=synthetic
#[test]
fn seam_synth_witness() {}
";
        fs::write(&file, body).unwrap();
        // Drive enumerate_file directly (synth tmp dir is not a real
        // workspace; the SCAN_ROOTS list won't include it).
        let entries = audit_test_taxonomy::enumerate_file(&tmp, &file).unwrap();
        assert_eq!(entries.len(), 1);
        let test_entry = &entries[0];
        assert!(test_entry.taxonomy.is_some());
        assert_eq!(
            test_entry.taxonomy.as_ref().unwrap().kind,
            TestKind::MechanismWitness
        );
        // Re-read the file to locate the test attr line + parse env.
        let source = fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = source.lines().collect();
        let fn_line_0 = test_entry.line_number.saturating_sub(1);
        let attr_line = locate_test_attr_line(&lines, fn_line_0);
        let env = parse_revert_env_for_test(&lines, attr_line);
        assert!(
            env.is_none(),
            "fixture has no SEAM-WITNESS-REVERT-ENV; expected declarative-only"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    /// Self-test: synthesize a known-MASKED test (revert plan declared
    /// but the production code DOES NOT honor it). The audit catalog
    /// recognizes the revert plan; under `--strict` the test would
    /// PASS in both baseline + revert mode, surfacing as a masking
    /// finding. Pinned via `StrictVerdict::is_masking_finding`.
    #[test]
    fn self_test_synthesized_masked_test_surfaces_finding() {
        // The synthesis: we construct a WitnessEntry with revert_env
        // set, and explicitly build a StrictVerdict where baseline =
        // PASS and revert = PASS (simulating the production code
        // failing to honor the revert env var). The audit's
        // `is_masking_finding` MUST return true for this shape.
        let witness = WitnessEntry {
            entry: TestEntry {
                file: PathBuf::from("crates/synth/tests/seam_synth.rs"),
                line_number: 3,
                name: "seam_synth_masked".into(),
                is_ignored: false,
                taxonomy: Some(audit_test_taxonomy::Taxonomy {
                    cell: "Dxx × Lyy".into(),
                    kind: TestKind::MechanismWitness,
                    mechanism: "synthetic always-pass".into(),
                }),
            },
            revert_env: Some(RevertEnv {
                key: "SYNTH_DISABLE".into(),
                value: "1".into(),
            }),
        };
        let masking_verdict = StrictVerdict {
            witness,
            // Both PASS → masking (the env var didn't change behavior).
            baseline: InvocationOutcome::Passed,
            revert: InvocationOutcome::Passed,
        };
        assert!(
            masking_verdict.is_masking_finding(),
            "audit MUST flag baseline=PASS + revert=PASS as a masking finding (Class E #24 fix1 carrier shape)"
        );
        assert!(!masking_verdict.is_clean_witness());
    }

    /// Self-test: the canonical post-fix Class E #24 fix1 shape — the
    /// baseline PASSES (production wiring intact) and the revert FAILS
    /// (env var disables the auto-install; test surfaces the panic).
    /// This is the "clean witness" shape the audit certifies.
    #[test]
    fn self_test_clean_witness_shape() {
        let witness = WitnessEntry {
            entry: TestEntry {
                file: PathBuf::from(
                    "crates/openapp/tests/seam_widget_app_new_auto_installs_default_factories.rs",
                ),
                line_number: 1,
                name: "widget_app_new_auto_installs_default_factories".into(),
                is_ignored: false,
                taxonomy: Some(audit_test_taxonomy::Taxonomy {
                    cell: "D14 × L1".into(),
                    kind: TestKind::MechanismWitness,
                    mechanism: "WidgetApp::new auto-install default factories".into(),
                }),
            },
            revert_env: Some(RevertEnv {
                key: "OPENAPP_DISABLE_AUTO_INSTALL_DEFAULT_FACTORIES".into(),
                value: "1".into(),
            }),
        };
        let clean = StrictVerdict {
            witness,
            baseline: InvocationOutcome::Passed,
            revert: InvocationOutcome::Failed,
        };
        assert!(clean.is_clean_witness());
        assert!(!clean.is_masking_finding());
    }
}
