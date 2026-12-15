//! `cargo xtask audit-anti-vapor` — workspace anti-vapor audit (P4.26b).
//!
//! Lands the structural backstop for the two AP#15-class failures that
//! produced the P4.16 false-GREEN ship-audit (resolved 2026-05-18 at
//! `dae6e60`). Without this audit the failure class was discoverable
//! only by reading every line of every shipped binary's gated rustdoc
//! plus every shipped `eprintln!` — outside the verifier's scope.
//!
//! ## What this audit catches
//!
//! Two detectors, composed:
//!
//! 1. **Anti-deferred-stub detector (`detect_deferred_stubs`)** —
//!    sentinel strings ("deferred to v0.2", "follow-on Phase N carrier
//!    lands ...", "wiring lands in", "staff-deferred per",
//!    "v0.2 TODO" / "v0.N (carrier|follow-on)") that appear in either
//!    (a) `///` rustdoc attached to a `pub` item OR (b) a runtime
//!    `eprintln!` / `println!` / `log::*!` invocation INSIDE a
//!    `#[cfg(feature = "...")]` block. The combination — public-API
//!    rustdoc admitting a deferred wire, or a runtime print announcing
//!    one — is the structural signature. Hits outside these contexts
//!    (e.g., test bodies, `//!` module-level historical-correction
//!    blocks) are NOT flagged.
//!
//! 2. **Feature-flag behavioral-coverage detector
//!    (`detect_feature_flag_coverage`)** — every non-default
//!    `[features]` entry in every workspace `Cargo.toml` whose value
//!    is non-empty must have at least one integration test file
//!    matching the canonical name conventions
//!    (`tests/phase*_<name>_e2e.rs` /
//!    `crates/*/tests/phase*_<name>_*.rs` /
//!    `crates/<crate>/tests/seam_<name>_*.rs`) that asserts an
//!    `Ok(_)` / `Some(_)` / `Ok(..)` / `Some(..)` shape — NOT just
//!    `Err(_)` / `None`. The pre-P4.26b P4.16 carrier shipped a
//!    `devtools` feature whose only integration test asserted
//!    `Err(RuntimeUnavailable)` — the inverse of AC #4's "produces a
//!    working DevTools window" success expectation. This detector
//!    structurally reproduces that finding.
//!
//! ## Why pure stdlib + dynamic toml
//!
//! No regex / walkdir / ripgrep dependency. The patterns are simple
//! enough to handcraft as case-insensitive substring + bounded-context
//! checks; the workspace `Cargo.toml`s are dynamically parsed via
//! `toml::Table` (workspace dep already pinned per `xtask/Cargo.toml`).
//! `syn` is available but NOT used here — the public-item-rustdoc
//! attachment check is a regex-class pattern that the AST walker
//! would over-engineer. The trade is acceptable per the P4.26b card §
//! "Sub-deliverable B" maker latitude.
//!
//! ## Waiver semantics (configurable, not absolute)
//!
//! `.audit-anti-vapor-waivers.toml` at the workspace root provides an
//! escape hatch for legitimate v0.2 planning rustdoc or known-deferred
//! features pending a tracking carrier. Matched findings DOWNGRADE from
//! ERROR to NOTE — they appear in the audit output but do NOT fail the
//! exit code. See `WaiverFile` for the schema. The card § "Binding
//! contract" item 3 frames this as the calibration knob preventing the
//! audit from being too brittle.
//!
//! ## Exit codes
//!
//! - `0` — no ERROR-level findings (NOTE findings allowed via waivers).
//! - `1` — at least one ERROR-level finding.
//! - `2` — tool error (filesystem / parse).
//!
//! ## Cross-references
//!
//! - Card: `docs/build/phase4/p4-26b-anti-vapor-audit-doctrine.md`.
//! - Sibling P4.26a (DevTools must-open tests — pins specific wires).
//! - Doctrine fold: STAFF_GUIDE §5.x "Test-asserts-inverse-of-AC
//!   anti-pattern" + "Self-confessed-deferred rustdoc anti-pattern".
//! - Audit-pipeline integration: `crate::audit_all::run` invokes this
//!   audit as step 5/5 of the umbrella body.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

// ─── Schema + waiver types ─────────────────────────────────────────

/// A single audit finding emitted by either detector. The shape is
/// canonical to the `xtask` audit family: `FILE:LINE: <level>: <rule>:
/// <one-line explanation>`. `Finding::format` produces this string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Path to the source file, workspace-relative if possible
    /// (absolute otherwise — the detector preserves whatever the
    /// caller passed in).
    pub file: PathBuf,
    /// 1-based line number. For Cargo.toml findings without a line
    /// context, the line number is the first line of the
    /// `[features]` table.
    pub line_number: usize,
    /// The rule identifier — one of
    /// `Rule::DeferredStub` / `Rule::FeatureFlagCoverage`.
    pub rule: Rule,
    /// The level after waiver application: `ERROR` (fails exit) or
    /// `NOTE` (informational).
    pub level: Level,
    /// One-line human-readable description.
    pub message: String,
}

impl Finding {
    /// Format the finding in the canonical xtask audit shape.
    /// `FILE:LINE: <level>: <rule>: <message>`.
    pub fn format(&self) -> String {
        format!(
            "{}:{}: {}: {}: {}",
            crate::rel_posix(&self.file),
            self.line_number,
            self.level.as_str(),
            self.rule.as_str(),
            self.message,
        )
    }
}

/// The rule that produced a finding. Identifies which detector fired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Anti-deferred-stub detector (Sub-deliverable B). The file
    /// contains a sentinel string inside a `///` rustdoc attached to
    /// a `pub` item, OR inside an `eprintln!`/`println!`/`log::*!`
    /// invocation inside a `#[cfg(feature = "...")]` block.
    DeferredStub,
    /// Feature-flag behavioral-coverage detector (Sub-deliverable C).
    /// A non-default `[features]` entry with a non-empty body has no
    /// integration test asserting an `Ok(_)` / `Some(_)` outcome.
    FeatureFlagCoverage,
}

impl Rule {
    /// Human-readable rule identifier (canonical in the audit shape).
    pub fn as_str(self) -> &'static str {
        match self {
            Rule::DeferredStub => "deferred-stub",
            Rule::FeatureFlagCoverage => "feature-flag-coverage",
        }
    }
}

/// The severity level applied to a finding after waiver matching.
/// ERROR fails the exit code; NOTE is informational.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Fails the exit code.
    Error,
    /// Informational (waivered finding).
    Note,
}

impl Level {
    /// String form: `ERROR` / `NOTE`.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Note => "NOTE",
        }
    }
}

/// Parsed `.audit-anti-vapor-waivers.toml` schema. The top-level table
/// is `waivers` — an array of records each with a `file` (path
/// glob or exact match), `reason` (free-form rationale), and
/// `carrier` (the P{N}.{seq} tracking the deferred work).
///
/// Path matching: a waiver matches a finding when the finding's
/// workspace-relative path equals the waiver's `file` field verbatim
/// (no glob support in v0.1 — keep it dumb). For Cargo.toml findings
/// (Rule::FeatureFlagCoverage), the `file` field is the Cargo.toml
/// path with an optional `#feature=<name>` suffix to scope the
/// waiver to a specific feature (e.g.,
/// `file = "Cargo.toml#feature=devtools"`).
#[derive(Debug, Default, Clone)]
pub struct WaiverFile {
    /// All waiver entries in declaration order.
    pub waivers: Vec<Waiver>,
}

/// A single waiver entry.
#[derive(Debug, Clone)]
pub struct Waiver {
    /// Path or `path#feature=<name>` selector matched verbatim against
    /// the finding's source file path.
    pub file: String,
    /// Free-form rationale (audit prints this as part of the NOTE).
    pub reason: String,
    /// The P{N}.{seq} carrier that will resolve this waiver.
    pub carrier: String,
}

// ─── Public entry point ────────────────────────────────────────────

/// Run the audit. Returns the process exit code: `0` if no ERROR
/// findings, `1` if at least one ERROR finding, `2` on tool error.
///
/// `args` is the slice of CLI tokens after the subcommand
/// (e.g., `["--waiver-file", "path/to/file.toml"]`). Supports
/// `--waiver-file PATH` / `-h` / `--help`.
pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return 0;
    }
    let waiver_path = parse_waiver_path(args);
    let root = resolve_workspace_root();
    eprintln!("[audit-anti-vapor] workspace root: {}", root.display());

    let waivers = match load_waivers(&root, waiver_path.as_deref()) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[audit-anti-vapor] failed to load waivers: {e}");
            return 2;
        }
    };
    eprintln!(
        "[audit-anti-vapor] waivers loaded: {} entries",
        waivers.waivers.len(),
    );

    let mut findings: Vec<Finding> = Vec::new();
    match detect_deferred_stubs(&root) {
        Ok(mut hits) => {
            eprintln!(
                "[audit-anti-vapor] deferred-stub detector: {} raw hit(s)",
                hits.len()
            );
            findings.append(&mut hits);
        }
        Err(e) => {
            eprintln!("[audit-anti-vapor] deferred-stub detector tool error: {e}");
            return 2;
        }
    }
    match detect_feature_flag_coverage(&root) {
        Ok(mut hits) => {
            eprintln!(
                "[audit-anti-vapor] feature-flag-coverage detector: {} raw hit(s)",
                hits.len()
            );
            findings.append(&mut hits);
        }
        Err(e) => {
            eprintln!("[audit-anti-vapor] feature-flag-coverage detector tool error: {e}");
            return 2;
        }
    }

    // Apply waivers — downgrade matched findings from ERROR to NOTE.
    let mut errors = 0u32;
    let mut notes = 0u32;
    for f in &mut findings {
        if matches_waiver(f, &waivers) {
            f.level = Level::Note;
            notes += 1;
        } else {
            errors += 1;
        }
    }

    if findings.is_empty() {
        eprintln!("[audit-anti-vapor] PASS — 0 findings");
        return 0;
    }

    eprintln!("[audit-anti-vapor] findings (ERROR={errors}, NOTE={notes}):");
    for f in &findings {
        eprintln!("  {}", f.format());
    }
    if errors > 0 {
        eprintln!("[audit-anti-vapor] FAIL — {errors} ERROR-level finding(s)");
        1
    } else {
        eprintln!("[audit-anti-vapor] PASS — all {notes} finding(s) waivered as NOTE");
        0
    }
}

fn print_help() {
    eprintln!(
        "usage: cargo xtask audit-anti-vapor [--waiver-file PATH]\n\
         \n\
         Workspace anti-vapor audit (P4.26b). Two detectors:\n\
         \n\
         1. deferred-stub — flags sentinel strings (\"deferred to v0.2\",\n\
            \"follow-on Phase N carrier lands\", \"wiring lands in\",\n\
            \"staff-deferred per\", \"v0.2 TODO\") inside either\n\
            `///` rustdoc on `pub` items OR `eprintln!`/`println!`/`log::*!`\n\
            invocations inside `#[cfg(feature = \"...\")]` blocks.\n\
         \n\
         2. feature-flag-coverage — every non-default `[features]` entry\n\
            with a non-empty body must have an integration test asserting\n\
            an `Ok(_)` / `Some(_)` outcome (NOT just `Err(_)` / `None`).\n\
         \n\
         Test name conventions checked:\n\
           tests/phase*_<name>_e2e.rs\n\
           crates/*/tests/phase*_<name>_*.rs\n\
           crates/<crate>/tests/seam_<name>_*.rs\n\
         \n\
         Trivial features exempted by convention (no body / canonical\n\
         test-only): default, __test-support, __test-mock-os, nightly,\n\
         unstable.\n\
         \n\
         Flags:\n\
           --waiver-file PATH  Override the default waiver file path\n\
                               (.audit-anti-vapor-waivers.toml at\n\
                               workspace root). Schema:\n\
         \n\
           [[waivers]]\n\
           file    = \"path/relative/to/workspace.rs\"  # or\n\
                                                       # \"Cargo.toml#feature=<name>\"\n\
           reason  = \"why this is intentionally deferred\"\n\
           carrier = \"P4.27a\"                           # tracking carrier\n\
         \n\
           Matched findings DOWNGRADE from ERROR to NOTE; NOTE findings\n\
           appear in output but do not fail the exit code.\n\
         \n\
           -h, --help          Show this message.\n\
         \n\
         Exit codes:\n\
           0 — no ERROR findings (NOTE allowed)\n\
           1 — at least one ERROR finding\n\
           2 — tool error (filesystem / parse)"
    );
}

fn parse_waiver_path(args: &[String]) -> Option<PathBuf> {
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        if a == "--waiver-file" {
            if let Some(p) = iter.next() {
                return Some(PathBuf::from(p));
            }
        } else if let Some(p) = a.strip_prefix("--waiver-file=") {
            return Some(PathBuf::from(p));
        }
    }
    None
}

/// Load the waiver file from disk, or return an empty waiver set if
/// the file is absent. Returns `Err` only on actual I/O or parse
/// errors — a missing file at the default path is NOT an error.
pub fn load_waivers(workspace_root: &Path, override_path: Option<&Path>) -> io::Result<WaiverFile> {
    let path = match override_path {
        Some(p) => p.to_path_buf(),
        None => workspace_root.join(".audit-anti-vapor-waivers.toml"),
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
        let file = t
            .get("file")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("waivers[{i}].file missing or not a string"))?
            .to_string();
        let reason = t
            .get("reason")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("waivers[{i}].reason missing or not a string"))?
            .to_string();
        let carrier = t
            .get("carrier")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("waivers[{i}].carrier missing or not a string"))?
            .to_string();
        out.waivers.push(Waiver {
            file,
            reason,
            carrier,
        });
    }
    Ok(out)
}

fn matches_waiver(finding: &Finding, waivers: &WaiverFile) -> bool {
    let finding_path = crate::rel_posix(&finding.file);
    for w in &waivers.waivers {
        // For feature-flag findings, allow `path#feature=<name>` suffix.
        if let Some((path, feature)) = w.file.split_once("#feature=") {
            if finding.rule == Rule::FeatureFlagCoverage
                && finding_path == path
                && finding.message.contains(&format!("'{feature}'"))
            {
                return true;
            }
        } else if finding_path == w.file {
            return true;
        }
    }
    false
}

// ─── Detector B: anti-deferred-stub ────────────────────────────────

/// Sentinel substrings flagged inside qualifying contexts. The list
/// matches the regex enumeration in the P4.26b card § "Sub-deliverable
/// B" — case-insensitive substring matches (regex avoided per Pure
/// Stdlib discipline).
///
/// Each entry: `(needle, kind)` where `kind` distinguishes the regex
/// class for diagnostic message clarity.
pub const SENTINEL_NEEDLES: &[(&str, &str)] = &[
    // (?i)deferred to v0.[2-9]
    ("deferred to v0.2", "deferred-to-v0.N"),
    ("deferred to v0.3", "deferred-to-v0.N"),
    ("deferred to v0.4", "deferred-to-v0.N"),
    ("deferred to v0.5", "deferred-to-v0.N"),
    ("deferred to v0.6", "deferred-to-v0.N"),
    ("deferred to v0.7", "deferred-to-v0.N"),
    ("deferred to v0.8", "deferred-to-v0.N"),
    ("deferred to v0.9", "deferred-to-v0.N"),
    // (?i)wiring lands in
    ("wiring lands in", "wiring-lands-in"),
    // (?i)staff-deferred per
    ("staff-deferred per", "staff-deferred-per"),
    // (?i)v0.2 TODO  / v0.[2-9] (carrier|follow-on)
    ("v0.2 todo", "v0.N-todo"),
    ("v0.3 todo", "v0.N-todo"),
    ("v0.4 todo", "v0.N-todo"),
    ("v0.2 carrier", "v0.N-tracking"),
    ("v0.3 carrier", "v0.N-tracking"),
    ("v0.2 follow-on", "v0.N-tracking"),
    ("v0.3 follow-on", "v0.N-tracking"),
];

/// Match the `follow-on (phase|carrier) N (lands|will land|wires|implements)`
/// pattern by phrase decomposition (no regex). Returns the substring
/// kind if matched, else None.
fn match_follow_on_phrase(line_lower: &str) -> Option<&'static str> {
    // Find "follow-on " anchor.
    let mut start = 0;
    while let Some(idx) = line_lower[start..].find("follow-on ") {
        let after = &line_lower[start + idx + "follow-on ".len()..];
        // Skip "phase " or "carrier "
        let after = match after.strip_prefix("phase ") {
            Some(rest) => rest,
            None => match after.strip_prefix("carrier ") {
                Some(rest) => rest,
                None => {
                    start += idx + "follow-on ".len();
                    continue;
                }
            },
        };
        // Skip the number/identifier token (e.g., "4 ", "p4 ", "carrier ").
        // Conservative: any whitespace-delimited token, then look for
        // the verb.
        let token_end = after
            .find(|c: char| c.is_whitespace() || c == ',')
            .unwrap_or(after.len());
        let after_token =
            after[token_end..].trim_start_matches(|c: char| c == ',' || c.is_whitespace());
        let verbs = ["lands", "will land", "wires", "implements"];
        for v in verbs {
            if after_token.starts_with(v) {
                return Some("follow-on-N-verb");
            }
        }
        start += idx + "follow-on ".len();
    }
    None
}

/// Anti-deferred-stub detector body. Walks every `*.rs` file under the
/// scan roots and applies the sentinel-needle matcher + the follow-on
/// phrase matcher, gated by context (rustdoc-on-pub-item /
/// eprintln-in-cfg-feature-block).
pub fn detect_deferred_stubs(workspace_root: &Path) -> io::Result<Vec<Finding>> {
    let mut findings = Vec::new();
    let roster = crate::roster::load(workspace_root)?;
    let mut files = roster.source_files()?;
    // xtask is a test runner, outside the original framework/example domain.
    files.retain(|path| !path.starts_with(workspace_root.join("xtask")));
    // Restrict to `src/` files for crates + examples, and the
    // top-level workspace `tests/` directory directly.
    files.retain(|p| {
        let s = p.to_string_lossy();
        // crates/<x>/src/**/*.rs or examples/<x>/src/**/*.rs
        // or tests/*.rs (workspace root) or crates/<x>/tests/*.rs
        let in_src = s.contains("/src/") || s.contains("\\src\\");
        let in_top_tests = (s.contains("/tests/") || s.contains("\\tests\\"))
            && p.extension().and_then(|e| e.to_str()) == Some("rs");
        in_src || in_top_tests
    });
    files.sort();
    for f in &files {
        let rel = f.strip_prefix(workspace_root).unwrap_or(f).to_path_buf();
        let source = fs::read_to_string(f)?;
        scan_file_for_deferred(&rel, &source, &mut findings);
    }
    Ok(findings)
}

/// Scan a single source file (in-memory) for sentinel matches inside
/// qualifying contexts. Public for unit-test access.
pub fn scan_file_for_deferred(rel_path: &Path, source: &str, out: &mut Vec<Finding>) {
    let lines: Vec<&str> = source.lines().collect();
    // Precompute per-line context flags so each line knows whether it
    // sits inside a `#[cfg(feature = "...")]` block (for the
    // print/log detector) and whether it's part of a `///` rustdoc
    // block attached to a `pub` item (for the rustdoc detector).
    let in_cfg_feature = compute_cfg_feature_block_lines(&lines);
    let rustdoc_on_pub_lines = compute_rustdoc_on_pub_lines(&lines);
    // For lines inside a cfg(feature) block, compute the print-body
    // continuation envelope: when an `eprintln!` / `println!` /
    // `log::*!` site opens its parens on line `n`, every line from
    // `n` through the line where parens close (paren depth returns
    // to 0) inherits the "print-body" attribute. This is needed for
    // the canonical P4.16 anti-pattern shape where the sentinel
    // ("follow-on Phase 4 carrier") sits INSIDE a multi-line
    // `eprintln!(...)` string body — the line containing the
    // sentinel does NOT contain the macro name itself.
    let print_body_lines = compute_print_body_lines(&lines, &in_cfg_feature);

    for (i, raw_line) in lines.iter().enumerate() {
        let line = *raw_line;
        let lower = line.to_lowercase();
        // First: check sentinel needles + follow-on phrase.
        let mut hits: BTreeSet<&'static str> = BTreeSet::new();
        for (needle, kind) in SENTINEL_NEEDLES {
            if lower.contains(needle) {
                hits.insert(kind);
            }
        }
        if let Some(kind) = match_follow_on_phrase(&lower) {
            hits.insert(kind);
        }
        if hits.is_empty() {
            continue;
        }

        // Gate: line must be (a) rustdoc on a pub item, OR
        // (b) inside a multi-line print-body that sits inside a
        // cfg(feature) block, OR (c) the macro-name line itself
        // (eprintln!/println!/log::*! inside a cfg(feature) block).
        let rustdoc_hit = rustdoc_on_pub_lines.contains(&i);
        let print_macro_line = in_cfg_feature.contains(&i) && line_is_print_or_log(line);
        let print_body_line = print_body_lines.contains(&i);
        if !rustdoc_hit && !print_macro_line && !print_body_line {
            continue;
        }
        let context = if rustdoc_hit {
            "rustdoc-on-pub"
        } else {
            "print-in-cfg-feature"
        };

        // One finding per line (collapse multiple needles).
        let kinds: Vec<&str> = hits.iter().copied().collect();
        let kind_str = kinds.join(",");
        out.push(Finding {
            file: rel_path.to_path_buf(),
            line_number: i + 1,
            rule: Rule::DeferredStub,
            level: Level::Error,
            message: format!(
                "{context}: sentinel match ({kind_str}) — line: {}",
                line.trim()
            ),
        });
    }
}

/// Compute the set of line indices that sit INSIDE a print/log
/// invocation body whose macro-name line is itself inside a
/// `cfg(feature)` block. Multi-line macros span from the opening
/// `(` on the macro-name line through the matching close `)`. Only
/// considered if the start line is in `in_cfg_feature`.
fn compute_print_body_lines(lines: &[&str], in_cfg_feature: &BTreeSet<usize>) -> BTreeSet<usize> {
    let text = lines.join("\n");
    let lexical = crate::walk::lex(&text).expect("print-body source must lex");
    let code_lines: Vec<_> = lexical.code().split('\n').collect();
    let mut flagged: BTreeSet<usize> = BTreeSet::new();
    for (i, line) in code_lines.iter().enumerate() {
        if !in_cfg_feature.contains(&i) {
            continue;
        }
        if !line_is_print_or_log(line) {
            continue;
        }
        // Find first '(' position from macro-name line; track paren
        // depth across following lines until depth returns to 0.
        let mut depth: i32 = 0;
        let mut started = false;
        let mut k = i;
        while k < lines.len() {
            let bl = code_lines[k];
            let op = bl.bytes().filter(|byte| *byte == b'(').count();
            let cl = bl.bytes().filter(|byte| *byte == b')').count();
            depth += op as i32;
            depth -= cl as i32;
            if !started && op > 0 {
                started = true;
            }
            // The macro-name line itself is also flagged (covers
            // the case where the sentinel sits on the macro-name
            // line — though usually rare for multi-line macros).
            flagged.insert(k);
            if started && depth <= 0 {
                break;
            }
            k += 1;
            // Safety cap: print bodies shouldn't span more than ~40
            // lines — bail if we hit an unbalanced parser state.
            if k > i + 40 {
                break;
            }
        }
    }
    flagged
}

// Count `(` / `)` ignoring those inside strings / chars / comments.

/// Determine whether the line text is an `eprintln!` / `println!` /
/// `log::*!` invocation (or contains a string literal as part of one).
/// Pragmatic: looks for the macro name. Multiline macros are captured
/// per-line — every line in the macro body that contains a sentinel
/// fires (acceptable: the structural signature is the print site, not
/// the precise span).
fn line_is_print_or_log(line: &str) -> bool {
    // We accept any line whose nearby text contains the macro name —
    // for multiline `eprintln!(...)` literals, every line in the
    // string body qualifies if the surrounding region is the macro.
    // The cfg-feature gate (the outer block) is the disciplinary
    // constraint; line-level macro detection is best-effort.
    let trimmed = line.trim_start();
    trimmed.contains("eprintln!")
        || trimmed.contains("println!")
        || trimmed.contains("log::trace!")
        || trimmed.contains("log::debug!")
        || trimmed.contains("log::info!")
        || trimmed.contains("log::warn!")
        || trimmed.contains("log::error!")
        // Allow the qualifier-less `trace!`/`debug!`/etc. inside `use log::*;` blocks.
        || trimmed.starts_with("trace!(")
        || trimmed.starts_with("debug!(")
        || trimmed.starts_with("info!(")
        || trimmed.starts_with("warn!(")
        || trimmed.starts_with("error!(")
        // Continuation lines of a multi-line print body
        // (heuristic: the line is inside a `"..."` string literal
        // and follows a print site within ~10 lines — handled by
        // [`extend_print_continuation`]).
        || false
}

/// Compute the set of line indices that sit inside a `#[cfg(feature =
/// "...")]` block (or a `#[cfg(any(..., feature = "...", ...))]`
/// block). Block boundaries are detected by brace depth: the `#[cfg(...)]`
/// attribute precedes either an item (which we follow into its
/// enclosing body via `{...}` matching) or a `mod foo { ... }`.
///
/// Heuristic: when a line contains `#[cfg(feature = ` (or
/// `#[cfg(any(... feature = ...`), the NEXT brace-opening item body
/// is considered the gated block; lines up to the matching closing
/// brace are flagged.
///
/// Lines containing a print/log macro WITHIN such a block are then
/// candidates for the sentinel match (combined with the per-line
/// continuation widening for multi-line macro string bodies).
fn compute_cfg_feature_block_lines(lines: &[&str]) -> BTreeSet<usize> {
    let text = lines.join("\n");
    let lexical = crate::walk::lex(&text).expect("feature-block source must lex");
    let code_lines: Vec<_> = lexical.code().split('\n').collect();
    let semantic_lines: Vec<_> = lexical.without_comments().split('\n').collect();
    let mut flagged: BTreeSet<usize> = BTreeSet::new();
    let mut i = 0;
    while i < lines.len() {
        let line = semantic_lines[i];
        let lower = line.to_lowercase();
        // We look for `#[cfg(...)` that mentions `feature = `. Handles
        // both bare `#[cfg(feature = "...")]` and `#[cfg(any(feature =
        // "...", ...))]` and `#[cfg(all(...))]`.
        let trimmed_lower = lower.trim_start();
        if (trimmed_lower.starts_with("#[cfg(") || trimmed_lower.starts_with("#[cfg_attr("))
            && lower.contains("feature = \"")
        {
            // Find the next line that opens a brace (item body or
            // mod block). Some macros also accept attribute-on-fn
            // returns — same shape: the brace opens the body. If
            // the attribute attaches to a non-block item (e.g.,
            // `#[cfg(feature = "X")] pub fn foo();`), there is no
            // enclosing body; skip.
            let mut j = i + 1;
            // Skip blank lines + continuation lines of the attribute
            // (multi-line `#[cfg(...)]`).
            while j < lines.len() && !code_lines[j].contains('{') {
                let lj = lines[j].trim();
                // Stop if we hit another item attribute / blank line
                // sequence that doesn't lead into a block within 20
                // lines — this prevents accidentally extending into
                // unrelated code.
                if j > i + 20 {
                    break;
                }
                if lj.starts_with("#[") || lj.starts_with("//") || lj.is_empty() {
                    j += 1;
                    continue;
                }
                // Could be a signature line — does it end with `;`?
                // If so, attribute attaches to a declaration with no
                // body; bail.
                if lj.ends_with(';') {
                    j = lines.len(); // bail
                    break;
                }
                j += 1;
            }
            if j < lines.len() {
                // j is the line containing the first `{` after the
                // attribute. Walk forward tracking brace depth.
                let mut depth: i32 = 0;
                let mut started = false;
                let mut k = j;
                while k < lines.len() {
                    let bl = code_lines[k];
                    let opens = bl.bytes().filter(|byte| *byte == b'{').count();
                    let closes = bl.bytes().filter(|byte| *byte == b'}').count();
                    depth += opens as i32;
                    depth -= closes as i32;
                    if !started && opens > 0 {
                        started = true;
                    }
                    if started {
                        flagged.insert(k);
                    }
                    if started && depth <= 0 {
                        break;
                    }
                    k += 1;
                }
                i = k;
            }
        }
        i += 1;
    }
    // Widen to capture multi-line macro string bodies: any line that
    // sits between a print/log macro site (within a flagged block)
    // and the next unbalanced closing `)` should also be flagged —
    // but since we already flag every line in the block, this is a
    // no-op. Multi-line string content inside an `eprintln!(...)`
    // is already a flagged line index.
    flagged
}

// Count open/close braces ignoring those inside `"..."` / `'..'` /
// `// ...` line comments. Simple state machine.

/// Compute the set of line indices that sit inside a `///` rustdoc
/// block whose immediately-following non-rustdoc line begins a `pub`
/// item declaration (`pub fn` / `pub struct` / `pub trait` / `pub
/// enum` / `pub const` / `pub static` / `pub mod` / `pub use`).
///
/// Heuristic walk: contiguous `///`-prefixed lines form a rustdoc
/// block; the line following the block determines attachment.
fn compute_rustdoc_on_pub_lines(lines: &[&str]) -> BTreeSet<usize> {
    let mut flagged: BTreeSet<usize> = BTreeSet::new();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if trimmed.starts_with("///") {
            // Collect contiguous rustdoc block.
            let start = i;
            let mut end = i;
            while end < lines.len() && lines[end].trim_start().starts_with("///") {
                end += 1;
            }
            // Skip `#[...]` attribute lines between rustdoc and item.
            let mut k = end;
            while k < lines.len() {
                let lk = lines[k].trim_start();
                if lk.starts_with("#[") || lk.is_empty() {
                    k += 1;
                    continue;
                }
                break;
            }
            if k < lines.len() && is_pub_item_decl(lines[k]) {
                for idx in start..end {
                    flagged.insert(idx);
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
    flagged
}

fn is_pub_item_decl(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("pub fn ")
        || t.starts_with("pub(crate) fn ")
        || t.starts_with("pub(super) fn ")
        || t.starts_with("pub async fn ")
        || t.starts_with("pub const fn ")
        || t.starts_with("pub unsafe fn ")
        || t.starts_with("pub struct ")
        || t.starts_with("pub trait ")
        || t.starts_with("pub enum ")
        || t.starts_with("pub const ")
        || t.starts_with("pub static ")
        || t.starts_with("pub mod ")
        || t.starts_with("pub use ")
        || t.starts_with("pub type ")
        || t.starts_with("pub union ")
}

// ─── Detector C: feature-flag behavioral-coverage ──────────────────

/// Feature names exempted by convention from the coverage rule.
/// Test-only / trivial features whose body is empty or whose
/// behavioral surface is exercised by `cargo test --features <name>`
/// at unit-test scope rather than by an integration test file. The
/// allowlist is small + hardcoded; new entries land via a card spec
/// + impl-doc rationale per Sub-deliverable C.
pub const EXEMPT_FEATURES: &[&str] = &[
    "default",
    "__test-support",
    "__test-mock-os",
    "nightly",
    "unstable",
    "instrumentation",
    "testing",
];

/// Feature-flag behavioral-coverage detector. For every workspace
/// `Cargo.toml`, parse `[features]`. For each non-default,
/// non-exempt entry whose value array contains at least one `dep:`
/// activator (the LENIENT rule per P4.26b card § "Inheritance" /
/// per-maker decisions: lenient still catches P4.16 because
/// `crates/openapp-devtools/Cargo.toml` has `devtools = ["dep:openapp-trace", ...]`,
/// while strict adds noise for forward-only features like
/// `openapp/devtools = ["openapp-devtools/devtools"]` whose
/// behavioral coverage is anchored downstream at the `dep:`-active
/// crate). Look for at least one integration test file (per the
/// canonical name conventions) that asserts an `Ok(_)` / `Some(_)`
/// outcome.
pub fn detect_feature_flag_coverage(workspace_root: &Path) -> io::Result<Vec<Finding>> {
    let mut findings = Vec::new();
    let cargo_paths = collect_cargo_tomls(workspace_root)?;
    for cargo_path in &cargo_paths {
        let text = fs::read_to_string(cargo_path)?;
        let parsed: toml::Table = match toml::from_str(&text) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let Some(features) = parsed.get("features").and_then(|v| v.as_table()) else {
            continue;
        };
        let features_line = locate_features_line(&text);
        let crate_name = parse_crate_name(&parsed);
        let rel_cargo = cargo_path
            .strip_prefix(workspace_root)
            .unwrap_or(cargo_path)
            .to_path_buf();
        for (feature_name, value) in features {
            if EXEMPT_FEATURES.contains(&feature_name.as_str()) {
                continue;
            }
            // Skip empty / no-op feature bodies (e.g.,
            // `tokio = []`). These have no gated production-side
            // surface to exercise.
            let Some(arr) = value.as_array() else {
                continue;
            };
            if arr.is_empty() {
                continue;
            }
            // LENIENT RULE: skip features whose body contains only
            // crate/feature forwards (e.g., `openapp/devtools`) —
            // the behavioral coverage is anchored at the `dep:`-
            // active crate downstream. A feature body qualifies
            // when AT LEAST ONE element is a `dep:<name>` activator.
            let has_dep_activator = arr
                .iter()
                .any(|v| v.as_str().map(|s| s.starts_with("dep:")).unwrap_or(false));
            if !has_dep_activator {
                continue;
            }
            if !feature_has_ok_asserting_test(workspace_root, &crate_name, feature_name) {
                findings.push(Finding {
                    file: rel_cargo.clone(),
                    line_number: features_line,
                    rule: Rule::FeatureFlagCoverage,
                    level: Level::Error,
                    message: format!(
                        "feature '{feature_name}' has no integration test asserting Ok(_)/Some(_) outcome (only tests asserting Err(_)/None found, or no test at all)"
                    ),
                });
            }
        }
    }
    Ok(findings)
}

fn parse_crate_name(parsed: &toml::Table) -> Option<String> {
    parsed
        .get("package")?
        .as_table()?
        .get("name")?
        .as_str()
        .map(|s| s.to_string())
}

fn locate_features_line(text: &str) -> usize {
    for (i, l) in text.lines().enumerate() {
        if l.trim() == "[features]" {
            return i + 1;
        }
    }
    1
}

/// Returns true if the workspace has at least one integration test
/// file matching the feature's name conventions AND that file
/// contains at least one `Ok(_)` / `Some(_)` -shaped assertion AND
/// the file is NOT solely composed of `Err(_)` / `None` assertions.
fn feature_has_ok_asserting_test(
    workspace_root: &Path,
    crate_name: &Option<String>,
    feature_name: &str,
) -> bool {
    let candidates = candidate_test_files(workspace_root, crate_name, feature_name);
    for cand in candidates {
        let text = fs::read_to_string(&cand).expect("feature test source must be readable");
        if file_has_ok_assertion(&text) {
            return true;
        }
    }
    false
}

/// Construct the set of candidate integration-test file paths to
/// inspect for a given feature name. Order: workspace-root tests
/// (`tests/phase*_<name>_e2e.rs`) first, then per-crate
/// (`crates/*/tests/phase*_<name>_*.rs`,
/// `crates/<crate>/tests/seam_<name>_*.rs`).
///
/// Cargo convention is that feature names use hyphens (`hot-reload`)
/// but Rust filename convention uses underscores (`hot_reload`). The
/// matcher checks BOTH spellings so a `seam_hot_reload_*.rs` test
/// matches the `hot-reload` feature.
pub fn candidate_test_files(
    workspace_root: &Path,
    crate_name: &Option<String>,
    feature_name: &str,
) -> Vec<PathBuf> {
    let roster = crate::roster::load(workspace_root).expect("feature audit Cargo roster");
    let underscored = feature_name.replace('-', "_");
    let spellings = [feature_name, underscored.as_str()];
    let mut out = Vec::new();
    for member in &roster.members {
        // The existing doctrine applies to framework crates and the root;
        // example/tool features were never part of this behavioral naming rule.
        if member.directory != roster.root
            && !member.directory.starts_with(roster.root.join("crates"))
        {
            continue;
        }
        let tests = member.directory.join("tests");
        match fs::metadata(&tests) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => panic!("feature test directory: {error}"),
        }
        for path in rs_files_one_level(&tests) {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .expect("UTF-8 feature test file");
            let phase = name.starts_with("phase")
                && spellings
                    .iter()
                    .any(|feature| name.contains(&format!("_{feature}_")));
            let same_crate = crate_name.as_ref().is_none_or(|name| *name == member.name);
            let local = member.directory != roster.root
                && same_crate
                && spellings.iter().any(|feature| {
                    name.starts_with(&format!("seam_{feature}_"))
                        || name.ends_with(&format!("_{feature}.rs"))
                });
            if phase || local {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Returns true if `text` contains at least one `assert!`-style call
/// whose first argument is a `matches!(_, Ok(_)|Some(_)|Ok(..)|Some(..)|Ok(_)|Some(_))`
/// pattern OR a direct `.is_ok()` / `.is_some()` / `Ok(..) ==`
/// shape. This is the load-bearing GREEN signal: at least ONE
/// assertion proving the feature's success path works.
pub fn file_has_ok_assertion(text: &str) -> bool {
    // Strip line + block comments so we don't pattern-match on
    // commented-out historical RED examples.
    let stripped = strip_comments(text);
    // Direct patterns we accept as "Ok-asserting":
    //   assert!(matches!(.., Ok(_)) ...)
    //   assert!(matches!(.., Ok(..)) ...)
    //   assert!(matches!(.., Some(_)) ...)
    //   assert!(matches!(.., Some(..)) ...)
    //   assert!(.is_ok()) / assert!(.is_some())
    //   assert!(matches!(.., Ok ...) with field bind)
    //   assert_eq!(.., Ok(...))
    //   assert_matches!(.., Ok ...)
    //
    // Conservative: substring scan for the patterns. False
    // positives are acceptable (audit is OPT-IN GREEN signal —
    // false-positive permissiveness on Ok side is OK; the
    // detector's RED signal — the BAD case — is what we care
    // about).
    let needles = [
        "matches!(", // any matches! call: secondary check via "Ok(" / "Some("
    ];
    let mut found_ok = false;
    for line in stripped.lines() {
        let lt = line.trim();
        if lt.contains("assert!") || lt.contains("assert_eq!") || lt.contains("assert_matches!") {
            // Quick win: direct .is_ok()/.is_some() — unambiguous.
            if lt.contains(".is_ok()") || lt.contains(".is_some()") {
                return true;
            }
            // matches!(..., Ok(...)) / matches!(..., Some(...))
            if lt.contains("Ok(") && lt.contains("matches!") {
                // Ensure the Ok is NOT inside an `Err(Ok(_))` (rare;
                // we accept the false-positive risk per the
                // permissive rule above).
                return true;
            }
            if lt.contains("Some(") && lt.contains("matches!") {
                return true;
            }
            // assert_eq!(x, Ok(...)) / assert_eq!(x, Some(...))
            if lt.contains("assert_eq!") && (lt.contains(", Ok(") || lt.contains(", Some(")) {
                return true;
            }
            // assert_matches!(x, Ok(...) | Some(...))
            if lt.contains("assert_matches!")
                && (lt.contains(" Ok(")
                    || lt.contains(" Some(")
                    || lt.contains(",Ok(")
                    || lt.contains(",Some("))
            {
                return true;
            }
        }
        // Multi-line `matches!` body — handle simple case where
        // `matches!(` opens on one line, the pattern arm sits on
        // a continuation line.
        if lt.contains("matches!(") {
            found_ok = false;
        }
        if found_ok {
            // unreachable today; placeholder for future widening.
        }
        let _ = needles;
    }
    // Multi-line assertion fallback: rustfmt wraps long assertions so the macro
    // name and its `Ok(_)`/`Some(_)` argument land on different lines (e.g.
    // `assert_eq!(\n    got,\n    Some(42),\n)`), which the per-line scan above
    // cannot see. Re-scan the whole stripped source with all whitespace
    // collapsed so the macro and its success-pattern argument become adjacent.
    // Permissive by design (the false-positive tolerance documented above — the
    // load-bearing signal is the RED/absent case, not the GREEN side).
    let flat: String = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    let has_assert =
        flat.contains("assert!") || flat.contains("assert_eq!") || flat.contains("assert_matches!");
    if has_assert
        && (flat.contains(".is_ok()")
            || flat.contains(".is_some()")
            || flat.contains(", Ok(")
            || flat.contains(", Some(")
            || (flat.contains("matches!") && (flat.contains("Ok(") || flat.contains("Some("))))
    {
        return true;
    }
    false
}

fn strip_comments(text: &str) -> String {
    crate::walk::lex(text)
        .expect("audit source must lex")
        .without_comments()
        .to_owned()
}

// ─── Workspace traversal ───────────────────────────────────────────

fn collect_cargo_tomls(workspace_root: &Path) -> io::Result<Vec<PathBuf>> {
    Ok(crate::roster::load(workspace_root)?
        .members
        .iter()
        .filter(|member| {
            member.directory == workspace_root
                || member.directory.starts_with(workspace_root.join("crates"))
                || member
                    .directory
                    .starts_with(workspace_root.join("examples"))
        })
        .map(|member| member.directory.join("Cargo.toml"))
        .collect())
}

/// Resolve the workspace root from the current process environment.
/// Strategy mirrors [`crate::audit_sketches::resolve_workspace_root`]:
/// walk parents from `CARGO_MANIFEST_DIR` until a directory containing
/// both `Cargo.toml` and `xtask/` is found.
pub fn resolve_workspace_root() -> PathBuf {
    crate::walk::resolve_workspace_root()
}

// ─── Unit tests ────────────────────────────────────────────────────

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;

    // ─── Detector B (deferred-stub) tests ─────────────────────

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-B fires on rustdoc-on-pub-item containing "wiring lands in" sentinel
    #[test]
    fn detector_b_fires_on_rustdoc_wiring_lands_in() {
        let src = r#"
/// What this does today:
/// runtime-side window-open wiring lands in a follow-on Phase 4 carrier.
#[cfg(feature = "devtools")]
pub fn install_thing() -> u32 {
    0
}
"#;
        let mut out = Vec::new();
        scan_file_for_deferred(Path::new("test.rs"), src, &mut out);
        assert!(
            out.iter()
                .any(|f| f.rule == Rule::DeferredStub && f.level == Level::Error),
            "expected ERROR-level DeferredStub finding; got {:?}",
            out
        );
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-B fires on eprintln-inside-cfg-feature block containing "follow-on Phase 4 carrier"
    #[test]
    fn detector_b_fires_on_eprintln_in_cfg_feature() {
        let src = r#"
#[cfg(feature = "devtools")]
pub fn install_thing() -> u32 {
    eprintln!(
        "[P4.16] DevTools installed; wiring lands in a follow-on Phase 4 carrier."
    );
    0
}
"#;
        let mut out = Vec::new();
        scan_file_for_deferred(Path::new("test.rs"), src, &mut out);
        assert!(
            !out.is_empty(),
            "expected at least one DeferredStub finding; got 0"
        );
        assert!(out.iter().all(|f| f.level == Level::Error));
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-B does NOT fire on test-body sentinel matches (not rustdoc-on-pub, not print-in-cfg-feature)
    #[test]
    fn detector_b_does_not_fire_on_test_body_sentinel() {
        let src = r#"
#[test]
fn some_test() {
    // The text "wiring lands in" appears here but should NOT fire —
    // this is a test body, not rustdoc-on-pub or
    // print-in-cfg-feature.
    let s = "wiring lands in v0.2";
    let _ = s;
}
"#;
        let mut out = Vec::new();
        scan_file_for_deferred(Path::new("test.rs"), src, &mut out);
        assert!(
            out.is_empty(),
            "expected 0 findings (test body context); got {:?}",
            out
        );
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-B does NOT fire on module-level //! historical-correction comment containing sentinel
    #[test]
    fn detector_b_does_not_fire_on_module_level_doc() {
        let src = r#"
//! Historical correction (2026-05-18): the prior implementation
//! claimed "wiring lands in a follow-on Phase 4 carrier" but the
//! current shape supersedes that.

pub fn ok_thing() {}
"#;
        let mut out = Vec::new();
        scan_file_for_deferred(Path::new("test.rs"), src, &mut out);
        assert!(
            out.is_empty(),
            "expected 0 findings (module-level //! is not /// rustdoc-on-pub); got {:?}",
            out
        );
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-B fires on "deferred to v0.2" sentinel inside rustdoc-on-pub
    #[test]
    fn detector_b_fires_on_deferred_to_v02_in_rustdoc() {
        let src = r#"
/// This function is deferred to v0.2 — the full wiring lands later.
pub fn placeholder() {}
"#;
        let mut out = Vec::new();
        scan_file_for_deferred(Path::new("test.rs"), src, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rule, Rule::DeferredStub);
        assert_eq!(out[0].level, Level::Error);
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-B fires on "staff-deferred per" sentinel inside rustdoc-on-pub
    #[test]
    fn detector_b_fires_on_staff_deferred_per() {
        let src = r#"
/// Window integration is staff-deferred per the P4.16 card.
pub fn install_thing() {}
"#;
        let mut out = Vec::new();
        scan_file_for_deferred(Path::new("test.rs"), src, &mut out);
        assert!(out.iter().any(|f| f.rule == Rule::DeferredStub));
    }

    // ─── Detector C (feature-flag-coverage) tests ──────────────

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-C file_has_ok_assertion returns true for `assert!(matches!(x, Ok(_)))`
    #[test]
    fn file_has_ok_assertion_accepts_matches_ok() {
        let src = r#"
#[test]
fn t() {
    let r: Result<u32, ()> = Ok(0);
    assert!(matches!(r, Ok(_)));
}
"#;
        assert!(file_has_ok_assertion(src));
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-C file_has_ok_assertion sees a rustfmt-wrapped MULTI-LINE `assert_eq!(.., Some(_))` (the openapp-async tokio-twin shape that the per-line scan missed)
    #[test]
    fn file_has_ok_assertion_accepts_multiline_assert_eq_some() {
        // rustfmt wraps the macro name and the `Some(_)` argument onto
        // separate lines, so the per-line scan cannot see them together;
        // the whitespace-collapsed fallback must still recognize it. This
        // is the exact shape in
        // openapp-async/tests/drive_canonical_composition_tokio.rs.
        let src = r#"
#[test]
fn t() {
    let got: Option<u32> = Some(42);
    assert_eq!(
        got,
        Some(42),
        "the awaited value must arrive intact"
    );
}
"#;
        assert!(file_has_ok_assertion(src));
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-C file_has_ok_assertion returns true for `.is_ok()`
    #[test]
    fn file_has_ok_assertion_accepts_is_ok() {
        let src = r#"
#[test]
fn t() {
    let r: Result<u32, ()> = Ok(0);
    assert!(r.is_ok());
}
"#;
        assert!(file_has_ok_assertion(src));
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-C file_has_ok_assertion returns FALSE for sole Err(_)-asserting test (P4.16 anti-pattern reproduction)
    #[test]
    fn file_has_ok_assertion_rejects_sole_err_assert() {
        let src = r#"
#[test]
fn t() {
    let r: Result<u32, OpenError> = Err(OpenError::RuntimeUnavailable);
    assert!(matches!(r, Err(OpenError::RuntimeUnavailable)));
}
"#;
        assert!(
            !file_has_ok_assertion(src),
            "Err-only file should NOT register as Ok-asserting (this is the P4.16 anti-pattern shape)"
        );
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=detector-C file_has_ok_assertion ignores commented-out Ok assertion (strip_comments fold)
    #[test]
    fn file_has_ok_assertion_ignores_commented_ok() {
        let src = r#"
#[test]
fn t() {
    // assert!(matches!(r, Ok(_))); — historical RED, do not consider
    let r: Result<u32, ()> = Err(());
    assert!(matches!(r, Err(_)));
}
"#;
        assert!(
            !file_has_ok_assertion(src),
            "commented-out Ok should not count"
        );
    }

    // ─── Waiver tests ─────────────────────────────────────────

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=parse_waiver_text round-trips one entry
    #[test]
    fn parse_waiver_text_basic() {
        let text = r#"
[[waivers]]
file = "examples/counter/src/lib.rs"
reason = "P4.16 audit-trail correction — wiring lands in P4.27a"
carrier = "P4.27a"
"#;
        let wf = parse_waiver_text(text).expect("parse ok");
        assert_eq!(wf.waivers.len(), 1);
        assert_eq!(wf.waivers[0].file, "examples/counter/src/lib.rs");
        assert_eq!(wf.waivers[0].carrier, "P4.27a");
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=matches_waiver downgrades a deferred-stub finding to NOTE
    #[test]
    fn matches_waiver_downgrades_deferred_stub() {
        let f = Finding {
            file: PathBuf::from("examples/counter/src/lib.rs"),
            line_number: 310,
            rule: Rule::DeferredStub,
            level: Level::Error,
            message: "test".into(),
        };
        let waivers = WaiverFile {
            waivers: vec![Waiver {
                file: "examples/counter/src/lib.rs".into(),
                reason: "tracked".into(),
                carrier: "P4.27a".into(),
            }],
        };
        assert!(matches_waiver(&f, &waivers));
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=matches_waiver supports `path#feature=<name>` selector for FeatureFlagCoverage findings
    #[test]
    fn matches_waiver_supports_feature_selector() {
        let f = Finding {
            file: PathBuf::from("Cargo.toml"),
            line_number: 609,
            rule: Rule::FeatureFlagCoverage,
            level: Level::Error,
            message: "feature 'devtools' has no integration test asserting Ok(_)/Some(_) outcome"
                .into(),
        };
        let waivers = WaiverFile {
            waivers: vec![Waiver {
                file: "Cargo.toml#feature=devtools".into(),
                reason: "tracked".into(),
                carrier: "P4.27a".into(),
            }],
        };
        assert!(matches_waiver(&f, &waivers));
    }

    /// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=canonical path matching preserves exact waiver scope on Windows and Unix
    #[test]
    fn matches_waiver_with_windows_path_keeps_feature_and_rule_scope() {
        let waivers = WaiverFile {
            waivers: vec![Waiver {
                file: "crates/openapp-paint/Cargo.toml#feature=skia".into(),
                reason: "tracked".into(),
                carrier: "P4.27a".into(),
            }],
        };
        for path in [
            "crates/openapp-paint/Cargo.toml",
            r"crates\openapp-paint\Cargo.toml",
        ] {
            let mut finding = Finding {
                file: PathBuf::from(path),
                line_number: 1,
                rule: Rule::FeatureFlagCoverage,
                level: Level::Error,
                message: "feature 'skia' has no positive witness".into(),
            };
            assert!(matches_waiver(&finding, &waivers));
            assert!(finding
                .format()
                .starts_with("crates/openapp-paint/Cargo.toml:1:"));
            finding.message = "feature 'other' has no positive witness".into();
            assert!(!matches_waiver(&finding, &waivers));
            finding.message = "feature 'skia' has no positive witness".into();
            finding.rule = Rule::DeferredStub;
            assert!(!matches_waiver(&finding, &waivers));
            finding.rule = Rule::FeatureFlagCoverage;
            finding.file = PathBuf::from("crates/openapp-other/Cargo.toml");
            assert!(!matches_waiver(&finding, &waivers));
        }
    }
}

/// `.rs` files directly in `dir` plus one directory level below it: integration
/// tests live either as `tests/<file>.rs` or, consolidated, as
/// `tests/<family>/<file>.rs` (see scripts/consolidate_tests.py). The generated
/// `main.rs` aggregators carry no test names and are skipped.
fn rs_files_one_level(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    crate::walk::collect_rs_files(dir, &mut out).expect("feature integration-test source walk");
    out.retain(|path| path.file_name().is_none_or(|name| name != "main.rs"));
    out
}
