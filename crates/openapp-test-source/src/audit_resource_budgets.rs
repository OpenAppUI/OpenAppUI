//! `cargo xtask audit-resource-budgets` — Phase 3.3 D11 resource-budget
//! tracker foundation (P3.3.11a).
//!
//! ## What this tool produces
//!
//! Reads `docs/build/phase3.3/RESOURCE_BUDGETS.md` (the canonical
//! per-binary × per-scenario × per-resource budget table), parses the
//! markdown tables in sections A/B/C, and reports drift against
//! observed measurements. Three modes:
//!
//! - `--report`    — print the parsed table + per-row drift verdicts;
//!   exit 0 regardless. **Foundation-card gate.**
//! - `--assert`    — fail (exit 1) on any row where the **measured floor**
//!   exceeds the documented ceiling × (1 + threshold/100).
//!   Default threshold = 10% per TEST_MATRIX §5 D11.
//!   **P3.3.11d wires this as the CI drift detector.**
//! - `--print-table` — pretty-print the parsed table without running any
//!   scenarios; verifies the markdown parser round-trip.
//!
//! The actual per-test scenario execution (running `cargo test --release`
//! per row + collecting live RSS / FD / time measurements) is delegated to
//! the per-cell consumer cards (P3.3.11b/c) which call
//! `BudgetTracker::assert_within` from their test bodies at test-time.
//! `--assert` here is the **static table-integrity gate** — it asserts
//! that the documented floors recorded in `RESOURCE_BUDGETS.md` are
//! themselves within the documented ceilings at the canonical 10%
//! threshold. The two gates are complementary: the per-cell tests catch
//! live drift, this xtask catches table drift (a maker silently widening
//! a floor without bumping the ceiling).
//!
//! ## Foundation card (not the cell flips)
//!
//! P3.3.11a lands the table + tracker infra. P3.3.11b consumes the L1+L3+L5
//! rows; P3.3.11c consumes the L7+L8 rows and corrects the
//! `phase3_todo_e2e_25_event_slice_dirty_propagation_correct_rss_bound`
//! RSS_BOUND_BYTES per Task #376. P3.3.11d wires `--assert` into CI as the
//! static table-integrity drift gate (this card).
//!
//! ## API stability contract (per card spec pitfall #3)
//!
//! The following public surface is STABLE through P3.3.11b/c landing:
//! `BudgetTable`, `BudgetRow`, `Resource`, `Platform`,
//! `DriftReport`, `DriftVerdict`, `BudgetTracker`, and the four
//! consumer-facing methods on `BudgetTracker`
//! (`new`, `drift`, `assert_within`, `assert_within_with_threshold`).
//!
//! Additive changes (new `Resource` variants, new methods) are allowed;
//! signature changes are NOT.
//!
//! ## Why pure stdlib (no markdown crate)
//!
//! Mirrors the audit_sketches.rs precedent — the budget table has a
//! fixed shape (pipe-delimited columns; `|` header rule below; sections
//! delimited by `### Section X — ...` headings). A line-oriented stdlib
//! parser is sufficient, deterministic, and avoids a new dependency for
//! a CI prerequisite that must build on fresh checkouts.

#![deny(missing_docs)]

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Canonical path of the budget markdown file, workspace-relative.
pub const BUDGETS_MARKDOWN_PATH: &str = "docs/build/phase3.3/RESOURCE_BUDGETS.md";

/// Default drift threshold (percent) per Phase 3 TEST_MATRIX §5 D11.
pub const DEFAULT_DRIFT_THRESHOLD_PCT: u32 = 10;

/// The resource axis a budget row tracks. Extensible via additive
/// variants (API stability contract — see module rustdoc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resource {
    /// RSS post-warmup growth (bytes). The dominant D11 axis;
    /// SA32 / SA66 / SA68 / Task #376 carrier.
    Rss,
    /// Open file-descriptor count (peak observed at end-of-test).
    /// D11 × L7 axis.
    FdCount,
    /// Time-per-frame, milliseconds. D11 × L5 axis. Reported as P95.
    TimePerFrameMs,
    /// `cargo test --release --test <name>` wall-clock elapsed (seconds).
    /// D11 × L0 axis (build / test driver dimension).
    CargoTestElapsedSecs,
}

impl Resource {
    /// Human-readable column header per RESOURCE_BUDGETS.md.
    pub fn label(self) -> &'static str {
        match self {
            Self::Rss => "RSS post-warmup growth",
            Self::FdCount => "FD count peak",
            Self::TimePerFrameMs => "Time-per-frame P95",
            Self::CargoTestElapsedSecs => "cargo test elapsed",
        }
    }

    /// Recognize a budget row's "Resource" cell content. The cell may
    /// contain extra qualifiers (e.g., "RSS post-warmup growth (bytes)";
    /// "RSS post-warmup growth (full deep tree)"); match the leading
    /// canonical prefix.
    pub fn from_cell(s: &str) -> Option<Self> {
        let s = s.trim();
        if s.starts_with("RSS startup peak") || s.starts_with("RSS post-warmup growth") {
            Some(Self::Rss)
        } else if s.starts_with("FD count") {
            Some(Self::FdCount)
        } else if s.starts_with("Time-per-frame") {
            Some(Self::TimePerFrameMs)
        } else if s.starts_with("`cargo test` elapsed") || s.starts_with("cargo test elapsed") {
            Some(Self::CargoTestElapsedSecs)
        } else {
            None
        }
    }
}

/// Per-platform variance disposition. Cross-platform = single budget
/// applies; macOS / Linux explicit when observed variance exceeds 10%.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// macOS arm64 (M-series) — primary maker host.
    MacosArm64,
    /// Linux x86_64 hosted CI.
    LinuxX86_64,
    /// Single cross-platform budget (observed variance ≤ 10%).
    CrossPlatform,
}

impl Platform {
    /// Default platform when the row carries no platform annotation —
    /// `CrossPlatform` per the budget-table convention.
    pub fn default_unannotated() -> Self {
        Self::CrossPlatform
    }
}

/// One parsed budget-table row.
#[derive(Debug, Clone)]
pub struct BudgetRow {
    /// Scenario name — matches the `tests/phase*.rs` test function or
    /// example-binary name (e.g., `phase1_counter_e2e`,
    /// `examples/todo startup`).
    pub scenario: String,
    /// Resource axis.
    pub resource: Resource,
    /// Current empirical floor in CANONICAL UNITS for the resource
    /// (bytes for RSS; count for FD; milliseconds for frame time;
    /// seconds for cargo elapsed). `None` for `TBD` rows (populated
    /// by consumer cards).
    pub floor: Option<u64>,
    /// Documented ceiling in canonical units.
    pub ceiling: u64,
    /// Human-readable workload description (assertion phase).
    pub workload: String,
    /// Recovery action prose if drift > threshold.
    pub recovery_action: String,
    /// Pointer back to the source — typically a `tests/*.rs:N` reference
    /// or an example-binary `main.rs` path.
    pub source: String,
    /// Per-platform variance disposition.
    pub platform: Platform,
}

/// The full parsed budget table.
#[derive(Debug, Clone, Default)]
pub struct BudgetTable {
    /// All rows parsed from sections A/B/C. Order is the markdown order.
    pub rows: Vec<BudgetRow>,
}

impl BudgetTable {
    /// Parse the canonical `RESOURCE_BUDGETS.md` file from the workspace
    /// root. Errors on missing file or malformed table syntax.
    pub fn load_from_workspace(root: &Path) -> Result<Self, BudgetError> {
        let path = root.join(BUDGETS_MARKDOWN_PATH);
        let body = fs::read_to_string(&path).map_err(|e| BudgetError::Io {
            path: path.clone(),
            source: e,
        })?;
        Self::parse(&body)
    }

    /// Pure parser — operates on the full markdown body string. Used by
    /// `load_from_workspace` AND by unit tests with synthetic inputs.
    pub fn parse(body: &str) -> Result<Self, BudgetError> {
        let mut rows = Vec::new();
        let mut in_table = false;
        let mut saw_header_rule = false;
        for (idx, raw) in body.lines().enumerate() {
            let line = raw.trim();
            // A markdown table starts with a header row like `| Scenario | Resource | ... |`
            // followed by a separator row like `|---|---|---|`. Subsequent `|`-led rows
            // are data rows until a blank line or non-pipe line.
            if line.starts_with('|') {
                if !in_table {
                    // Likely a header row — accept; expect a separator next.
                    in_table = true;
                    saw_header_rule = false;
                    continue;
                }
                if !saw_header_rule {
                    // The separator row contains `---` and pipes only.
                    if line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                        saw_header_rule = true;
                        continue;
                    }
                    // Two `|`-led rows back-to-back without a separator: treat as data.
                    // (Tolerant; doesn't fire in the canonical document.)
                    saw_header_rule = true;
                }
                // Data row.
                match parse_data_row(line, idx + 1) {
                    Ok(Some(row)) => rows.push(row),
                    Ok(None) => { /* row not a budget-table row (different schema) */ }
                    Err(e) => return Err(e),
                }
            } else {
                in_table = false;
                saw_header_rule = false;
            }
        }
        Ok(Self { rows })
    }

    /// Find a row by (scenario, resource). Returns the first match per
    /// markdown order.
    pub fn find(&self, scenario: &str, resource: Resource) -> Option<&BudgetRow> {
        self.rows
            .iter()
            .find(|r| r.scenario == scenario && r.resource == resource)
    }

    /// All rows for a given scenario across resources.
    pub fn rows_for_scenario(&self, scenario: &str) -> Vec<&BudgetRow> {
        self.rows
            .iter()
            .filter(|r| r.scenario == scenario)
            .collect()
    }

    /// Count of rows with `floor: Some(_)` (i.e., not yet `TBD`).
    pub fn measured_count(&self) -> usize {
        self.rows.iter().filter(|r| r.floor.is_some()).count()
    }

    /// Count of `TBD` rows awaiting consumer-card measurement.
    pub fn tbd_count(&self) -> usize {
        self.rows.iter().filter(|r| r.floor.is_none()).count()
    }
}

/// Parse a single `| ... | ... | ... |` data row.
///
/// The canonical schema is:
/// `| Scenario | Resource | Floor | Ceiling | Workload | Recovery | Source |`
///
/// Other tables in the document (e.g., a 5-column TEST_MATRIX-style
/// table) are skipped by returning `Ok(None)`.
fn parse_data_row(line: &str, line_no: usize) -> Result<Option<BudgetRow>, BudgetError> {
    let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
    if cells.len() < 7 {
        return Ok(None);
    }
    // Header row detection — skip the column-title row.
    if cells[0].eq_ignore_ascii_case("Scenario") {
        return Ok(None);
    }
    let scenario_cell = cells[0];
    let resource_cell = cells[1];
    let floor_cell = cells[2];
    let ceiling_cell = cells[3];
    let workload_cell = cells[4];
    let recovery_cell = cells[5];
    let source_cell = cells[6];

    let resource = match Resource::from_cell(resource_cell) {
        Some(r) => r,
        None => return Ok(None), // Not a recognized budget row — skip.
    };

    let scenario = strip_inline_code(scenario_cell);
    let floor = parse_value_cell(floor_cell, resource).map_err(|e| BudgetError::ParseValue {
        line: line_no,
        column: "Current empirical floor".into(),
        cell: floor_cell.to_string(),
        detail: e,
    })?;
    let ceiling = match parse_value_cell(ceiling_cell, resource) {
        Ok(Some(v)) => v,
        Ok(None) => {
            // TBD ceiling — accept; some rows are placeholders. Use sentinel u64::MAX
            // so consumer-card `assert_within` calls trivially pass until P3.3.11d
            // pins the value.
            u64::MAX
        }
        Err(e) => {
            return Err(BudgetError::ParseValue {
                line: line_no,
                column: "Documented ceiling".into(),
                cell: ceiling_cell.to_string(),
                detail: e,
            });
        }
    };

    Ok(Some(BudgetRow {
        scenario,
        resource,
        floor,
        ceiling,
        workload: strip_inline_code(workload_cell),
        recovery_action: strip_inline_code(recovery_cell),
        source: strip_inline_code(source_cell),
        platform: Platform::default_unannotated(),
    }))
}

/// Strip markdown inline-code backticks. Handles three shapes:
/// 1. Whole cell wrapped: `` `foo` `` → `foo`.
/// 2. Leading code span + trailing prose: `` `foo` (post-warmup) `` → `foo (post-warmup)`.
/// 3. No wrapping: `foo` → `foo`.
///
/// Strategy: simply remove every backtick character (acceptable here
/// because backticks never appear as content in scenario / workload
/// columns of the canonical table).
fn strip_inline_code(s: &str) -> String {
    s.trim().replace('`', "")
}

/// Parse a value cell to canonical units (bytes for RSS, count for FD,
/// ms for frame time, seconds for cargo elapsed). Returns `Ok(None)` on
/// `TBD` / empty cells.
///
/// Strategy: scan the cell for **the first (number, unit) pair** where
/// the unit is a canonical suffix for the resource axis (B / KiB / MiB /
/// GiB / KB / MB for RSS; "ms" / "s" for time; bare integer for FD).
/// Numbers without a recognized unit are tolerated only for plain
/// dimensionless counts (FD count, plain frame ms with empty unit).
/// Pre-numeric prose like "P3.2.4 verifier observed ~5.156 MiB" is
/// correctly recognized: the parser finds `5.156 MiB`, NOT `3.2.4`.
fn parse_value_cell(cell: &str, resource: Resource) -> Result<Option<u64>, String> {
    let cleaned: String = cell.chars().filter(|c| !matches!(*c, '*' | '`')).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("TBD") {
        return Ok(None);
    }
    // Skip obvious narrative cells (prose without a digit).
    if !cleaned.chars().any(|c| c.is_ascii_digit()) {
        return Ok(None);
    }

    // Walk the string looking for a (number, unit) pair where unit matches
    // a canonical suffix for the resource. On miss, advance one position
    // and retry. Returns the first match.
    let bytes_chars: Vec<char> = cleaned.chars().collect();
    let mut i = 0usize;
    while i < bytes_chars.len() {
        // Look for a digit start.
        if !bytes_chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        // Collect a number run: digits / dot / underscore-as-grouping / comma.
        let num_start = i;
        let mut num_str = String::new();
        let mut dot_seen = false;
        while i < bytes_chars.len() {
            let c = bytes_chars[i];
            if c.is_ascii_digit() {
                num_str.push(c);
                i += 1;
            } else if c == '_' || c == ',' {
                // Grouping char; skip.
                i += 1;
            } else if c == '.' && !dot_seen {
                // Could be a decimal point OR a version-separator (e.g., "3.2.4").
                // Peek the NEXT char; if it's a digit AND the *next-next* non-digit
                // is NOT another dot, treat as decimal. Otherwise stop the number
                // here (version-style integer).
                let mut j = i + 1;
                let mut frac = String::new();
                while j < bytes_chars.len() && bytes_chars[j].is_ascii_digit() {
                    frac.push(bytes_chars[j]);
                    j += 1;
                }
                if !frac.is_empty() && (j >= bytes_chars.len() || bytes_chars[j] != '.') {
                    num_str.push('.');
                    num_str.push_str(&frac);
                    i = j;
                    dot_seen = true;
                } else {
                    // Version-separator like "3.2.4"; stop here without consuming the dot.
                    break;
                }
            } else {
                break;
            }
        }
        if num_str.is_empty() {
            i = num_start + 1;
            continue;
        }
        // Skip whitespace.
        while i < bytes_chars.len() && bytes_chars[i].is_whitespace() {
            i += 1;
        }
        // Collect a unit token — ASCII letters only.
        let unit_start = i;
        let mut unit_str = String::new();
        while i < bytes_chars.len() && bytes_chars[i].is_ascii_alphabetic() {
            unit_str.push(bytes_chars[i]);
            i += 1;
        }
        // Check the unit is canonical for the resource.
        if is_canonical_unit(&unit_str, resource) {
            let value: f64 = num_str
                .parse()
                .map_err(|e| format!("numeric parse `{num_str}`: {e}"))?;
            return Ok(Some(unit_to_canonical(value, &unit_str, resource)?));
        }
        // Not canonical — advance and retry (i is already past unit_start).
        // Ensure forward progress.
        if i == unit_start && i == num_start {
            i += 1;
        }
    }
    Ok(None)
}

/// Predicate: is `unit` a recognized canonical suffix for the resource?
fn is_canonical_unit(unit: &str, resource: Resource) -> bool {
    let u = unit.to_ascii_lowercase();
    match resource {
        Resource::Rss => matches!(u.as_str(), "b" | "kib" | "mib" | "gib" | "kb" | "mb"),
        Resource::FdCount => u.is_empty(), // FD is a bare integer.
        Resource::TimePerFrameMs => matches!(u.as_str(), "ms" | "s"),
        Resource::CargoTestElapsedSecs => {
            matches!(u.as_str(), "s" | "sec" | "secs" | "min" | "m" | "ms")
        }
    }
}

/// Convert a (value, unit) pair to canonical units for the resource axis.
fn unit_to_canonical(value: f64, unit: &str, resource: Resource) -> Result<u64, String> {
    let unit_lc = unit.to_ascii_lowercase();
    match resource {
        Resource::Rss => match unit_lc.as_str() {
            "b" | "" => Ok(value as u64),
            "kib" => Ok((value * 1024.0) as u64),
            "mib" => Ok((value * 1024.0 * 1024.0) as u64),
            "gib" => Ok((value * 1024.0 * 1024.0 * 1024.0) as u64),
            "kb" => Ok((value * 1000.0) as u64),
            "mb" => Ok((value * 1_000_000.0) as u64),
            other => Err(format!(
                "unknown RSS unit `{other}` (expected B / KiB / MiB)"
            )),
        },
        Resource::FdCount => Ok(value as u64),
        Resource::TimePerFrameMs => match unit_lc.as_str() {
            "ms" | "" => Ok(value as u64),
            "s" => Ok((value * 1000.0) as u64),
            other => Err(format!("unknown frame-time unit `{other}`")),
        },
        Resource::CargoTestElapsedSecs => match unit_lc.as_str() {
            "s" | "sec" | "secs" | "" => Ok(value as u64),
            "min" | "m" => Ok((value * 60.0) as u64),
            "ms" => Ok((value / 1000.0) as u64),
            other => Err(format!("unknown cargo-elapsed unit `{other}`")),
        },
    }
}

/// Drift verdict for one observation against a documented ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriftVerdict {
    /// Observation within the ceiling — no drift action needed.
    Within,
    /// Observation between ceiling and ceiling × (1 + threshold/100).
    /// Warn-mode signal; not a CI fail under default policy.
    Drift10,
    /// Observation exceeds ceiling × (1 + threshold/100). Asserts under
    /// `--assert` mode; the recovery action becomes binding.
    Over,
}

impl DriftVerdict {
    /// Short tag per CI output convention.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Within => "WITHIN",
            Self::Drift10 => "DRIFT≤10%",
            Self::Over => "OVER",
        }
    }
}

/// Drift report — one observation vs ceiling.
#[derive(Debug, Clone)]
pub struct DriftReport {
    /// Scenario name (echo of the input).
    pub scenario: String,
    /// Resource axis (echo of the input).
    pub resource: Resource,
    /// Observed value, canonical units.
    pub observed: u64,
    /// Documented ceiling, canonical units.
    pub ceiling: u64,
    /// Signed drift percent: `(observed - ceiling) / ceiling × 100`.
    /// Negative when observed ≤ ceiling.
    pub drift_pct: f64,
    /// Verdict.
    pub verdict: DriftVerdict,
}

impl fmt::Display for DriftReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{tag:>10} {scen} {res}: observed={obs} ceiling={ceil} drift={drift:+.2}%",
            tag = self.verdict.tag(),
            scen = self.scenario,
            res = self.resource.label(),
            obs = self.observed,
            ceil = self.ceiling,
            drift = self.drift_pct,
        )
    }
}

/// Compute a drift report from raw inputs. Pure function — used by the
/// `BudgetTracker` and unit-testable in isolation.
pub fn compute_drift(
    scenario: &str,
    resource: Resource,
    observed: u64,
    ceiling: u64,
    threshold_pct: u32,
) -> DriftReport {
    let drift_pct = if ceiling == 0 {
        0.0
    } else {
        (observed as f64 - ceiling as f64) / ceiling as f64 * 100.0
    };
    let verdict = if observed <= ceiling {
        DriftVerdict::Within
    } else if drift_pct <= threshold_pct as f64 {
        DriftVerdict::Drift10
    } else {
        DriftVerdict::Over
    };
    DriftReport {
        scenario: scenario.to_string(),
        resource,
        observed,
        ceiling,
        drift_pct,
        verdict,
    }
}

/// Consumer-facing tracker — wraps a `BudgetTable` and exposes the
/// assert / drift API.
pub struct BudgetTracker {
    table: BudgetTable,
    threshold_pct: u32,
}

impl BudgetTracker {
    /// Construct with the canonical 10% threshold.
    pub fn new(table: BudgetTable) -> Self {
        Self {
            table,
            threshold_pct: DEFAULT_DRIFT_THRESHOLD_PCT,
        }
    }

    /// Construct with a custom threshold (test-only escape hatch; per
    /// P3.3.11d the production default is 10%).
    pub fn with_threshold(table: BudgetTable, threshold_pct: u32) -> Self {
        Self {
            table,
            threshold_pct,
        }
    }

    /// Underlying parsed table accessor (used by `--print-table`).
    pub fn table(&self) -> &BudgetTable {
        &self.table
    }

    /// Threshold accessor.
    pub fn threshold_pct(&self) -> u32 {
        self.threshold_pct
    }

    /// Compute a drift report without asserting. Returns `None` if the
    /// scenario × resource pair is absent from the table (consumer-card
    /// makers MUST check; an absent row indicates an unregistered
    /// scenario — that itself is a P3.3.11d CI signal).
    pub fn drift(&self, scenario: &str, resource: Resource, observed: u64) -> Option<DriftReport> {
        let row = self.table.find(scenario, resource)?;
        Some(compute_drift(
            scenario,
            resource,
            observed,
            row.ceiling,
            self.threshold_pct,
        ))
    }

    /// Assert that an observation is within the documented ceiling +
    /// the configured threshold. Panics on `Over`. The panic message
    /// includes the row's `recovery_action`.
    ///
    /// **AP#15 framing.** This API is the **assert-mode witness** —
    /// the panic IS the witness; the recovery action is the next step.
    pub fn assert_within(&self, scenario: &str, resource: Resource, observed: u64) {
        self.assert_within_with_threshold(scenario, resource, observed, self.threshold_pct);
    }

    /// Assert with a custom threshold; otherwise identical to
    /// `Self::assert_within`.
    pub fn assert_within_with_threshold(
        &self,
        scenario: &str,
        resource: Resource,
        observed: u64,
        threshold_pct: u32,
    ) {
        let Some(row) = self.table.find(scenario, resource) else {
            panic!(
                "[budget-tracker] scenario `{scenario}` (resource={:?}) is NOT registered in \
                 RESOURCE_BUDGETS.md. Per AP#11 BINDING, every resource-asserting test MUST \
                 have a corresponding row. Add the row to docs/build/phase3.3/RESOURCE_BUDGETS.md.",
                resource
            );
        };
        let report = compute_drift(scenario, resource, observed, row.ceiling, threshold_pct);
        if matches!(report.verdict, DriftVerdict::Over) {
            panic!(
                "[budget-tracker] {scenario} {res}: observed={obs} exceeds ceiling={ceil} \
                 by {drift:+.2}% (threshold {threshold_pct}%). Recovery action: {recovery}",
                res = resource.label(),
                obs = observed,
                ceil = row.ceiling,
                drift = report.drift_pct,
                recovery = row.recovery_action,
            );
        }
    }
}

/// Error type for the budget-tracker tool.
#[derive(Debug)]
pub enum BudgetError {
    /// Filesystem I/O error reading the markdown file.
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying error.
        source: std::io::Error,
    },
    /// Parser failed on a specific cell.
    ParseValue {
        /// 1-based line number in the markdown body.
        line: usize,
        /// Column header (canonical schema).
        column: String,
        /// Raw cell contents.
        cell: String,
        /// Detailed parser error message.
        detail: String,
    },
}

impl fmt::Display for BudgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(f, "i/o reading `{}`: {source}", path.display())
            }
            Self::ParseValue {
                line,
                column,
                cell,
                detail,
            } => write!(
                f,
                "parse error at line {line}, column `{column}`, cell `{cell}`: {detail}"
            ),
        }
    }
}

impl std::error::Error for BudgetError {}

// ─────────────────────────────────────────────────────────────────────
// Binary entry point — `cargo xtask audit-resource-budgets [mode]`
// ─────────────────────────────────────────────────────────────────────

/// Run the tracker binary. Args do NOT include `argv[0]` / subcommand
/// name; only trailing options. Returns process exit code.
pub fn run() -> i32 {
    run_with_args(&std::env::args().skip(2).collect::<Vec<_>>())
}

/// Inner entry — pre-parsed args, used by tests and the binary entry.
pub fn run_with_args(args: &[String]) -> i32 {
    let mode = if args.iter().any(|a| a == "--assert") {
        Mode::Assert
    } else if args.iter().any(|a| a == "--print-table") {
        Mode::PrintTable
    } else if args.iter().any(|a| a == "--report") {
        Mode::Report
    } else if args.is_empty() {
        // Default — `--report`, the safest mode for foundation-card landing.
        Mode::Report
    } else {
        eprintln!(
            "[audit-resource-budgets] unknown argument(s): {:?}\n\
             usage: cargo xtask audit-resource-budgets [--report | --assert | --print-table]",
            args
        );
        return 2;
    };

    let root = match find_workspace_root() {
        Some(p) => p,
        None => {
            eprintln!(
                "[audit-resource-budgets] error: could not locate workspace root \
                 (no Cargo.toml ancestor containing [workspace])"
            );
            return 2;
        }
    };
    println!(
        "[audit-resource-budgets] workspace root: {}",
        root.display()
    );

    let table = match BudgetTable::load_from_workspace(&root) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("[audit-resource-budgets] error: {e}");
            return 2;
        }
    };
    println!(
        "[audit-resource-budgets] parsed {} budget row(s) ({} measured, {} TBD)",
        table.rows.len(),
        table.measured_count(),
        table.tbd_count()
    );

    match mode {
        Mode::PrintTable => {
            print_table(&table);
            0
        }
        Mode::Report => {
            print_table(&table);
            println!(
                "\n[audit-resource-budgets] verdict: REPORT mode — no scenarios executed \
                 (consumer-card P3.3.11d wires --assert into CI). Foundation-card gate PASS."
            );
            0
        }
        Mode::Assert => {
            // P3.3.11d wires `--assert` as a CI drift detector against the
            // documented table: for every row with a measured `floor`, compute
            // the drift verdict (floor vs ceiling at the default 10% threshold)
            // and exit non-zero on any `Over` verdict. Rows without a measured
            // floor (`TBD`) are reported as "TBD-skipped" — they will be
            // populated by their consumer cards (the per-cell P3.3.11b/c tests
            // already enforce live drift via `BudgetTracker::assert_within` at
            // test-time; `--assert` here is the static table-integrity gate).
            //
            // The 10% threshold matches `BudgetTracker::DEFAULT_DRIFT_THRESHOLD_PCT`
            // + Phase 3 TEST_MATRIX §5 D11 directive + parent umbrella
            // P3.3.11 binding contract — single source-of-truth threshold.
            let threshold = DEFAULT_DRIFT_THRESHOLD_PCT;
            let mut measured = 0usize;
            let mut tbd_skipped = 0usize;
            let mut over = 0usize;
            let mut drift10 = 0usize;
            let mut within = 0usize;
            println!(
                "\n[audit-resource-budgets] ASSERT mode (threshold {threshold}% per TEST_MATRIX §5 D11):"
            );
            for row in &table.rows {
                let Some(floor) = row.floor else {
                    tbd_skipped += 1;
                    continue;
                };
                if row.ceiling == u64::MAX {
                    // TBD ceiling — no drift comparison possible until ceiling pinned.
                    tbd_skipped += 1;
                    continue;
                }
                measured += 1;
                let report =
                    compute_drift(&row.scenario, row.resource, floor, row.ceiling, threshold);
                match report.verdict {
                    DriftVerdict::Within => within += 1,
                    DriftVerdict::Drift10 => drift10 += 1,
                    DriftVerdict::Over => over += 1,
                }
                println!("  {report}");
            }
            println!(
                "\n[audit-resource-budgets] ASSERT summary: {measured} measured \
                 ({within} WITHIN, {drift10} DRIFT≤10%, {over} OVER); {tbd_skipped} TBD-skipped"
            );
            if over > 0 {
                eprintln!(
                    "[audit-resource-budgets] FAIL — {over} row(s) exceed ceiling by > {threshold}%. \
                     Recovery action per row in RESOURCE_BUDGETS.md."
                );
                1
            } else {
                println!(
                    "[audit-resource-budgets] verdict: ASSERT mode PASS — no rows over the {threshold}% drift threshold."
                );
                0
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Mode {
    Report,
    Assert,
    PrintTable,
}

fn print_table(table: &BudgetTable) {
    println!("\n[audit-resource-budgets] parsed table:");
    println!(
        "  {:<60} {:<25} {:>16} {:>16}  source",
        "scenario", "resource", "floor", "ceiling"
    );
    for r in &table.rows {
        let floor = r.floor.map(|v| v.to_string()).unwrap_or("TBD".into());
        let ceiling = if r.ceiling == u64::MAX {
            "TBD".into()
        } else {
            r.ceiling.to_string()
        };
        println!(
            "  {:<60.60} {:<25.25} {:>16} {:>16}  {}",
            r.scenario,
            r.resource.label(),
            floor,
            ceiling,
            r.source,
        );
    }
}

/// Locate the workspace root by walking up from `CARGO_MANIFEST_DIR` until
/// a `Cargo.toml` containing `[workspace]` is found.
fn find_workspace_root() -> Option<PathBuf> {
    Some(crate::walk::resolve_workspace_root())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_from_cell_recognizes_canonical_prefixes() {
        assert_eq!(
            Resource::from_cell("RSS post-warmup growth"),
            Some(Resource::Rss)
        );
        assert_eq!(
            Resource::from_cell("RSS post-warmup growth (bytes)"),
            Some(Resource::Rss)
        );
        assert_eq!(Resource::from_cell("RSS startup peak"), Some(Resource::Rss));
        assert_eq!(
            Resource::from_cell("FD count peak"),
            Some(Resource::FdCount)
        );
        assert_eq!(
            Resource::from_cell("Time-per-frame P95"),
            Some(Resource::TimePerFrameMs)
        );
        assert_eq!(
            Resource::from_cell("`cargo test` elapsed"),
            Some(Resource::CargoTestElapsedSecs)
        );
        assert_eq!(Resource::from_cell("Random other column"), None);
    }

    #[test]
    fn parse_value_cell_handles_mib() {
        assert_eq!(
            parse_value_cell("5 MiB", Resource::Rss).unwrap(),
            Some(5 * 1024 * 1024)
        );
        assert_eq!(
            parse_value_cell("**1 MiB** (1_048_576 B)", Resource::Rss).unwrap(),
            Some(1_048_576)
        );
        assert_eq!(
            parse_value_cell("5.5 MiB", Resource::Rss).unwrap(),
            Some((5.5 * 1024.0 * 1024.0) as u64)
        );
    }

    #[test]
    fn parse_value_cell_handles_kib_and_qualifiers() {
        assert_eq!(
            parse_value_cell("~720 KiB", Resource::Rss).unwrap(),
            Some(720 * 1024)
        );
        assert_eq!(
            parse_value_cell("≤ ~720 KiB (SA66 repro)", Resource::Rss).unwrap(),
            Some(720 * 1024)
        );
    }

    #[test]
    fn parse_value_cell_handles_underscored_bytes() {
        assert_eq!(
            parse_value_cell("1_048_576 B", Resource::Rss).unwrap(),
            Some(1_048_576)
        );
    }

    #[test]
    fn parse_value_cell_tbd_returns_none() {
        assert_eq!(parse_value_cell("TBD", Resource::Rss).unwrap(), None);
        assert_eq!(parse_value_cell("", Resource::Rss).unwrap(), None);
        assert_eq!(parse_value_cell("**TBD**", Resource::Rss).unwrap(), None);
    }

    #[test]
    fn parse_value_cell_frame_time_ms() {
        assert_eq!(
            parse_value_cell("16 ms", Resource::TimePerFrameMs).unwrap(),
            Some(16)
        );
    }

    #[test]
    fn parse_value_cell_cargo_elapsed_secs() {
        assert_eq!(
            parse_value_cell("30 s", Resource::CargoTestElapsedSecs).unwrap(),
            Some(30)
        );
        assert_eq!(
            parse_value_cell("**30 s**", Resource::CargoTestElapsedSecs).unwrap(),
            Some(30)
        );
    }

    #[test]
    fn parse_value_cell_fd_count_plain_number() {
        assert_eq!(parse_value_cell("50", Resource::FdCount).unwrap(), Some(50));
    }

    #[test]
    fn parse_data_row_minimal() {
        let row = parse_data_row(
            "| `phase1_counter_e2e` | RSS post-warmup growth | ~720 KiB | **1 MiB** | 100 cycles | File fix1 | `tests/phase1_counter_e2e.rs:280` |",
            42,
        )
        .unwrap()
        .expect("row parsed");
        assert_eq!(row.scenario, "phase1_counter_e2e");
        assert_eq!(row.resource, Resource::Rss);
        assert_eq!(row.floor, Some(720 * 1024));
        assert_eq!(row.ceiling, 1024 * 1024);
        assert!(row.workload.contains("100 cycles"));
        assert!(row.source.contains("phase1_counter_e2e"));
    }

    #[test]
    fn parse_data_row_skips_header_row() {
        let row = parse_data_row(
            "| Scenario | Resource | Current empirical floor | Documented ceiling | Workload | Recovery | Source |",
            1,
        )
        .unwrap();
        assert!(row.is_none());
    }

    #[test]
    fn parse_data_row_skips_unknown_resource_row() {
        // A different schema (e.g., a 5-col table) — skipped.
        let row = parse_data_row("| Foo | Some other column | x | y | z | w | v |", 5).unwrap();
        assert!(row.is_none());
    }

    #[test]
    fn parse_data_row_tbd_floor_and_ceiling() {
        let row = parse_data_row(
            "| `seam_x` | RSS post-warmup growth | TBD | TBD | mock | File fix1 | `tests/seam_x.rs` |",
            10,
        )
        .unwrap()
        .expect("parsed");
        assert_eq!(row.floor, None);
        assert_eq!(row.ceiling, u64::MAX);
    }

    #[test]
    fn compute_drift_within() {
        let report = compute_drift("foo", Resource::Rss, 900, 1000, 10);
        assert_eq!(report.verdict, DriftVerdict::Within);
        assert!(report.drift_pct < 0.0);
    }

    #[test]
    fn compute_drift_within_threshold() {
        // 1050 over 1000 = +5%; within 10% threshold.
        let report = compute_drift("foo", Resource::Rss, 1050, 1000, 10);
        assert_eq!(report.verdict, DriftVerdict::Drift10);
    }

    #[test]
    fn compute_drift_over_threshold() {
        // 1200 over 1000 = +20%; over 10% threshold.
        let report = compute_drift("foo", Resource::Rss, 1200, 1000, 10);
        assert_eq!(report.verdict, DriftVerdict::Over);
    }

    #[test]
    fn compute_drift_handles_zero_ceiling() {
        let report = compute_drift("foo", Resource::Rss, 100, 0, 10);
        assert_eq!(report.drift_pct, 0.0);
        // 100 > 0; not Within. Falls through to Drift10 (drift_pct=0 ≤ 10) or Over.
        // Per branch order: Within is when observed ≤ ceiling (false; 100 > 0);
        // drift_pct=0 ≤ 10 → Drift10. Acceptable for sentinel input.
        assert_ne!(report.verdict, DriftVerdict::Within);
    }

    #[test]
    fn drift_verdict_tag_strings() {
        assert_eq!(DriftVerdict::Within.tag(), "WITHIN");
        assert_eq!(DriftVerdict::Drift10.tag(), "DRIFT≤10%");
        assert_eq!(DriftVerdict::Over.tag(), "OVER");
    }

    #[test]
    fn budget_tracker_find_and_assert_within() {
        let body = "\n\
            | Scenario | Resource | Floor | Ceiling | Workload | Recovery | Source |\n\
            |---|---|---|---|---|---|---|\n\
            | `foo` | RSS post-warmup growth | 500 KiB | 1 MiB | mock | act | `src/foo.rs` |\n";
        let table = BudgetTable::parse(body).unwrap();
        assert_eq!(table.rows.len(), 1);
        let tracker = BudgetTracker::new(table);
        // Within ceiling — no panic.
        tracker.assert_within("foo", Resource::Rss, 800 * 1024);
        // Drift report shape.
        let r = tracker
            .drift("foo", Resource::Rss, 1024 * 1024 + 50_000)
            .expect("row exists");
        assert!(matches!(
            r.verdict,
            DriftVerdict::Drift10 | DriftVerdict::Over
        ));
        // Unknown scenario — drift returns None (no panic).
        assert!(tracker.drift("bar", Resource::Rss, 100).is_none());
    }

    #[test]
    #[should_panic(expected = "exceeds ceiling")]
    fn budget_tracker_assert_within_panics_on_over() {
        let body = "\n\
            | Scenario | Resource | Floor | Ceiling | Workload | Recovery | Source |\n\
            |---|---|---|---|---|---|---|\n\
            | `foo` | RSS post-warmup growth | 500 KiB | 1 MiB | mock | act | `src/foo.rs` |\n";
        let table = BudgetTable::parse(body).unwrap();
        let tracker = BudgetTracker::new(table);
        // 1.5 MiB over 1 MiB ceiling = +50%; over default 10% threshold.
        tracker.assert_within("foo", Resource::Rss, (1.5 * 1024.0 * 1024.0) as u64);
    }

    #[test]
    #[should_panic(expected = "NOT registered")]
    fn budget_tracker_assert_within_panics_on_unregistered_scenario() {
        let table = BudgetTable::default();
        let tracker = BudgetTracker::new(table);
        tracker.assert_within("never-registered", Resource::Rss, 100);
    }

    #[test]
    #[ignore = "reads files that are not in this repository"]
    fn budget_table_load_canonical_document_parses() {
        // The canonical RESOURCE_BUDGETS.md MUST parse without error.
        // This is the foundation-card "parser round-trip" gate.
        let root = match find_workspace_root() {
            Some(p) => p,
            None => return, // CI quirk; skip.
        };
        let table = BudgetTable::load_from_workspace(&root)
            .expect("canonical RESOURCE_BUDGETS.md must parse");
        // At least the 15 enumerated scenarios per the card spec.
        assert!(
            table.rows.len() >= 15,
            "expected ≥15 budget rows; got {} — \
             P3.3.11a foundation card scenario enumeration regressed",
            table.rows.len()
        );
        // At least one Rss row (the core resource).
        assert!(
            table.rows.iter().any(|r| r.resource == Resource::Rss),
            "expected ≥1 RSS row"
        );
        // The Task #376 carrier row MUST be present (parent-umbrella binding contract #2).
        assert!(
            table.rows.iter().any(|r| r
                .scenario
                .contains("phase3_todo_e2e_25_event_slice_dirty_propagation_correct_rss_bound")),
            "Task #376 carrier scenario (`phase3_todo_e2e_25_...`) MUST be in the table \
             per parent umbrella binding contract #2"
        );
    }

    #[test]
    fn rows_for_scenario_groups_by_name() {
        let body = "\n\
            | Scenario | Resource | Floor | Ceiling | Workload | Recovery | Source |\n\
            |---|---|---|---|---|---|---|\n\
            | `foo` | RSS post-warmup growth | 500 KiB | 1 MiB | mock | act | `src/foo.rs` |\n\
            | `foo` | FD count peak | 30 | 50 | mock | act | `src/foo.rs` |\n\
            | `bar` | RSS post-warmup growth | 1 MiB | 2 MiB | mock | act | `src/bar.rs` |\n";
        let table = BudgetTable::parse(body).unwrap();
        assert_eq!(table.rows_for_scenario("foo").len(), 2);
        assert_eq!(table.rows_for_scenario("bar").len(), 1);
        assert_eq!(table.rows_for_scenario("missing").len(), 0);
    }

    #[test]
    #[ignore = "reads files that are not in this repository"]
    fn assert_mode_canonical_document_is_clean() {
        // P3.3.11d static table-integrity drift gate: the current
        // RESOURCE_BUDGETS.md table MUST have every measured floor
        // within ceiling at the canonical 10% threshold. Any future
        // maker who silently widens a floor without bumping the ceiling
        // will trip this test (and the CI gate that wraps `--assert`).
        let root = match find_workspace_root() {
            Some(p) => p,
            None => return, // CI quirk; skip.
        };
        let table = BudgetTable::load_from_workspace(&root)
            .expect("canonical RESOURCE_BUDGETS.md must parse");
        let threshold = DEFAULT_DRIFT_THRESHOLD_PCT;
        for row in &table.rows {
            let Some(floor) = row.floor else { continue };
            if row.ceiling == u64::MAX {
                continue;
            }
            let report = compute_drift(&row.scenario, row.resource, floor, row.ceiling, threshold);
            assert!(
                !matches!(report.verdict, DriftVerdict::Over),
                "row `{}` ({}) is OVER the {threshold}% threshold: \
                 floor={} ceiling={} drift={:+.2}%. \
                 Recovery action: {}",
                row.scenario,
                row.resource.label(),
                floor,
                row.ceiling,
                report.drift_pct,
                row.recovery_action,
            );
        }
    }

    #[test]
    fn budget_error_display_carries_path_and_detail() {
        let err = BudgetError::ParseValue {
            line: 42,
            column: "Documented ceiling".into(),
            cell: "garbage".into(),
            detail: "no digits".into(),
        };
        let s = format!("{err}");
        assert!(s.contains("line 42"));
        assert!(s.contains("Documented ceiling"));
        assert!(s.contains("garbage"));
    }
}
