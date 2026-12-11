//! `cargo xtask audit-rustdoc-cross-crate` — V-27 heuristic linter for
//! cross-crate (non-widget) API rustdoc-claim accuracy (P3.3.13b-1
//! foundation + P3.3.13b-2 L4+L6 scope extension + P3.3.13b-3 L7+L8
//! scope extension; D13 dimension).
//!
//! ## Card lineage
//!
//! - **P3.3.13a-1** landed the widget paint-body heuristic +
//!   SHARED INFRA primitives in `crate::audit_rustdoc` —
//!   `crate::audit_rustdoc::contains_whole_word`,
//!   `crate::audit_rustdoc::is_v27_ok_escape_present`,
//!   `crate::audit_rustdoc::ESCAPE_MARKER`.
//! - **P3.3.13a-2** flipped the widget audit to ship-gate (exit 1 on
//!   findings) + landed CI + pre-commit + self-test.
//! - **P3.3.13b-1** extended the V-27 heuristic to non-widget crates:
//!   `crates/openapp-signals/src/` (L1) + `crates/openapp-style/src/`
//!   (L2). Reused the shared infra without re-architecture (sibling
//!   module, NOT a `xtask/src/audit_rustdoc/cross_crate.rs` subdirectory
//!   — keeping P3.3.13a's single-file shape avoids cardiac-arrest-risk
//!   reshuffles in `xtask/src/main.rs` per doctrine #2).
//! - **P3.3.13b-2** extends the scope to L4 (layout) +
//!   L6 (events/focus dispatch). L4 = entire `crates/openapp-layout/src/`
//!   directory (the L4 surface is a self-contained crate). L6 is a
//!   FILE ALLOWLIST inside `crates/openapp-widget/src/` because the
//!   crate spans L3 (widget/arena/runtime), L4 (layout helpers), and
//!   L6 (event/focus dispatch): scoping per-directory would either
//!   double-count L3 (handled by P3.3.13a's widget audit) or miss
//!   files. The allowlist `SCAN_FILES_L6` enumerates the load-
//!   bearing event/focus surfaces (`dispatch.rs`, `event.rs`,
//!   `focus.rs`, `hit_test.rs`, `interception.rs`,
//!   `find_bar_overlay.rs`). `Scope` was extended atomically with
//!   the new `scan_files: &'static [&'static str]` field
//!   (workspace-relative file paths); existing L1+L2 entries pass `&[]`
//!   for that field (backward-compatible).
//! - **P3.3.13b-3 (this card)** extends the scope to L7 (platform —
//!   `crates/openapp-platform/src/`) + L8 (umbrella + examples —
//!   `crates/openapp/src/` plus the v0.1 example binaries). L7 is
//!   dir-scoped over the entire `openapp-platform` crate (every file
//!   under `src/` is platform-bridge surface — NSApp / EventLoop /
//!   AppKit / clipboard / IME registry / find-bar registry / window
//!   handles). L8 is mixed: the umbrella `crates/openapp/src/` is
//!   dir-scoped via `SCAN_DIRS_L8_UMBRELLA`; the v0.1 user-binary
//!   examples are file-scoped via `SCAN_FILES_L8_EXAMPLES` because
//!   each example lives in its own crate with a single `src/main.rs`
//!   (plus a sole `lib.rs` in `examples/todo/`). The file allowlist
//!   enumerates the `main.rs` of every example crate so rustdoc on the
//!   `fn main()` or module-level item-rustdoc is in scope. With L7+L8
//!   landed the audit's full scope (`L1+L2+L4+L6+L7+L8`) is the LAST
//!   batch of the P3.3.13b umbrella + the entire D13 row of
//!   TEST_MATRIX.md §4 is structurally closed.
//!
//! ## Extensibility confirmation (Sub-deliverable A)
//!
//! The P3.3.13a-1 linter is extensible to non-widget APIs WITHOUT
//! re-architecture: the shared-infra primitives are `pub` and the
//! heuristic's widget-specific bits (`AP11_WIDGETS`, paint-body
//! scanning) sit in `audit_widgets` — completely orthogonal to the
//! cross-crate "production-caller-claim accuracy" pattern this module
//! implements. Confirmed.
//!
//! ## Heuristic shape (conservative high-confidence per umbrella
//! Pitfall 2)
//!
//! For every `.rs` file under each scope's scan-dirs (and each
//! workspace-relative scan-file in mixed-shape scopes like L8):
//!
//! 1. Walk the file line-by-line. When a contiguous `///` rustdoc
//!    block is found, collect the block.
//! 2. Scan each rustdoc block for a **caller-claim phrase** — any of:
//!     - `Called by `
//!     - `Invoked by `
//!     - `Called from `
//!     - `Production callers:`
//!     - `Production caller:`
//! 3. After the caller-claim phrase, look for the FIRST backticked
//!    identifier on the same line OR the next non-empty rustdoc line
//!    (e.g., `` `widget_runtime::drop_widget` ``). The identifier is
//!    parsed as the contents between the first `` ` `` and the
//!    matching `` ` `` and trimmed of `()` / `<...>` generics.
//! 4. Take the LAST path-segment of the identifier (the part after the
//!    final `::`) — this is the caller's bare name.
//! 5. Verify the bare name appears in at least ONE workspace `.rs`
//!    file (any crate, any depth), counted only outside rustdoc lines
//!    (lines starting with `///` or `//!`) AND outside the source file
//!    itself.
//! 6. Flag when the bare name has ZERO non-rustdoc workspace
//!    occurrences outside the source file.
//!
//! ## Why this pattern
//!
//! The canonical historical D13 witness was the **caret.rs:477-478**
//! rustdoc claim "Production callers: the per-window runtime invokes
//! this during construction" that was FALSE pre-Class-E-#24 fix. The
//! cross-crate heuristic codifies the catch — a rustdoc that names a
//! production caller MUST have that caller actually exist in
//! production code. The Class E #24 closure restored the truth of the
//! claim; this audit is the documentation-form catch-mechanism per the
//! AP#15 waiver framing.
//!
//! ## Escape mechanism
//!
//! Reuses the `crate::audit_rustdoc::ESCAPE_MARKER` (`V27-OK:`). A
//! `// V27-OK: <reason>` line ANYWHERE inside the rustdoc block of the
//! API exempts it. Citation discipline at code-review level per
//! P3.3.13a-1 precedent.
//!
//! ## Pure stdlib
//!
//! No `syn` / `regex` / `walkdir`. Line-oriented scan over a bounded
//! set of files. Same rationale as `crate::audit_sketches` and
//! [`crate::audit_rustdoc`]: hermetic, buildable on fresh checkouts.
//!
//! ## AP#15 waiver framing (per card binding contract #3)
//!
//! The `caret.rs:477-478` claim + Class E #24 closure remains the
//! live in-pipeline witness. The audit's heuristic is intentionally
//! fuzzy (false positives + false negatives by design per V-27
//! BINDING + umbrella card Pitfall 2), mitigated by the same
//! `V27-OK:` escape mechanism as the widget audit. See
//! `docs/build/impl/classE24-widget-app-auto-install-default-factories.md`.

#![deny(missing_docs)]

use crate::audit_rustdoc::{is_v27_ok_escape_present, ESCAPE_MARKER};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Directories scanned by the cross-crate rustdoc audit for L1 + L2
/// scope (P3.3.13b-1). Paths are workspace-relative.
///
/// - `crates/openapp-signals/src/` — L1 (signals).
/// - `crates/openapp-style/src/` — L2 (style/theme).
///
/// P3.3.13b-2 added `SCAN_DIRS_L4` (layout) + `SCAN_FILES_L6`
/// (event/focus dispatch surfaces). P3.3.13b-3 added `SCAN_DIRS_L7`
/// (platform crate) + `SCAN_DIRS_L8_UMBRELLA` (umbrella crate) +
/// `SCAN_FILES_L8_EXAMPLES` (v0.1 user-binary example main.rs).
pub const SCAN_DIRS_L1: &[&str] = &["crates/openapp-signals/src"];

/// L2 scan-dir constant (parallel to `SCAN_DIRS_L1`).
pub const SCAN_DIRS_L2: &[&str] = &["crates/openapp-style/src"];

/// L4 scan-dir constant (P3.3.13b-2). `crates/openapp-layout/src/` is
/// the load-bearing layout crate (`BoxConstraints`, `LayoutCtx`,
/// `taffy_integration`). No widget code lives there so no overlap with
/// P3.3.13a's widget audit.
pub const SCAN_DIRS_L4: &[&str] = &["crates/openapp-layout/src"];

/// L6 scan-FILE constant (P3.3.13b-2). The L6 surface is a SUBSET of
/// `crates/openapp-widget/src/` because the crate hosts L3 (widget /
/// arena / runtime), L4-adjacent (`layout.rs`), and L6 (event/focus
/// dispatch). An L6-only allowlist keeps the heuristic targeted on
/// the event/focus surfaces this card claims without re-auditing L3
/// files that P3.3.13a's widget audit already covers via
/// `crate::ap11_widgets::AP11_WIDGETS`.
///
/// Files in scope:
/// - `dispatch.rs` — three-phase event dispatch + IME event routing.
/// - `event.rs` — `EventCtx` / event types.
/// - `focus.rs` — `FocusManager` / tab-ring / scope stack.
/// - `hit_test.rs` — hit-test traversal feeding event dispatch.
/// - `interception.rs` — global event interception (FindBar etc.).
/// - `find_bar_overlay.rs` — overlay event-handling surface.
///
/// Excluded (L3 / non-L6 surfaces; if rustdoc audit is desired for
/// these, extend P3.3.13a's widget audit or add a separate L3-helpers
/// scope): `accessibility.rs`, `animation.rs`, `app.rs`, `arena.rs`,
/// `arena_context.rs`, `dirty.rs`, `error.rs`, `findable_registry.rs`,
/// `handle.rs`, `layout.rs`, `lib.rs`, `maybe_signal.rs`, `paint.rs`,
/// `runtime.rs`, `text_registry.rs`, `widget.rs`.
pub const SCAN_FILES_L6: &[&str] = &[
    "crates/openapp-widget/src/dispatch.rs",
    "crates/openapp-widget/src/event.rs",
    "crates/openapp-widget/src/focus.rs",
    "crates/openapp-widget/src/hit_test.rs",
    "crates/openapp-widget/src/interception.rs",
    "crates/openapp-widget/src/find_bar_overlay.rs",
];

/// L7 scan-dir constant (P3.3.13b-3). The L7 surface is the entire
/// `crates/openapp-platform/src/` directory — every file is part of
/// the platform-bridge layer (NSApp / EventLoop / AppKit bridge,
/// clipboard, dialog, accessibility, IME registry, find-bar registry,
/// window handles, event translation). The crate is self-contained at
/// the L7 layer per the Phase 3.3 TEST_MATRIX layer taxonomy: no
/// widget code or app code lives there. `src/macos/` is walked
/// recursively by `collect_rs_files` so the macOS-specific bridges
/// (`accessibility.rs`, `appearance.rs`, `clipboard.rs`, `dialog.rs`,
/// `mod.rs`) are covered.
pub const SCAN_DIRS_L7: &[&str] = &["crates/openapp-platform/src"];

/// L8 umbrella scan-dir constant (P3.3.13b-3). The umbrella public
/// façade `crates/openapp/src/` (today: `lib.rs` + `widget_app.rs`)
/// re-exports the framework's stable public API. Rustdoc here is the
/// most user-visible surface so any caller-claim regression here is
/// the highest-leverage catch.
///
/// Note: paired with `SCAN_FILES_L8_EXAMPLES` in the L8 scope entry —
/// the umbrella crate is dir-scoped while the example binaries are
/// file-scoped (each example crate has a single `src/main.rs`).
pub const SCAN_DIRS_L8_UMBRELLA: &[&str] = &["crates/openapp/src"];

/// L8 examples scan-FILE constant (P3.3.13b-3). The v0.1 user-binary
/// examples each live in their own crate with a single `src/main.rs`
/// entry point (plus a sole `lib.rs` in `examples/todo/` which is in
/// scope). Per-file allowlist (rather than dir-scope on `examples/`)
/// because:
///
/// 1. The `examples/` directory tree is not itself a crate; walking
///    every `.rs` under it would conflate per-example crate layouts.
/// 2. Each example crate is its OWN compilation unit with its OWN
///    `Cargo.toml`; the file allowlist enumerates them precisely.
/// 3. New example crates landing in future cards add ONE entry here
///    (cheap; enforces deliberate scope extension per V-27
///    conservative tuning).
///
/// Files in scope (v0.1):
/// - `examples/counter/src/main.rs`
/// - `examples/hello-window/src/main.rs`
/// - `examples/multi-window-counter/src/main.rs`
/// - `examples/text-playground/src/main.rs`
/// - `examples/todo/src/main.rs` + `examples/todo/src/lib.rs`
/// - `examples/widget-showcase/src/main.rs`
pub const SCAN_FILES_L8_EXAMPLES: &[&str] = &[
    "examples/counter/src/main.rs",
    "examples/hello-window/src/main.rs",
    "examples/multi-window-counter/src/main.rs",
    "examples/text-playground/src/main.rs",
    "examples/todo/src/lib.rs",
    "examples/todo/src/main.rs",
    "examples/widget-showcase/src/main.rs",
];

/// The caller-claim phrases the heuristic searches for in rustdoc
/// blocks. Case-sensitive substring match.
///
/// Each phrase implies the rustdoc names a production caller of the
/// API; the audit then verifies the caller exists in workspace code.
pub const CALLER_CLAIM_PHRASES: &[&str] = &[
    "Production callers:",
    "Production caller:",
    "Called by ",
    "Called from ",
    "Invoked by ",
];

/// Workspace-relative directories that constitute the workspace .rs
/// search corpus when verifying caller-claim identifiers.
///
/// All `.rs` files under any of these are eligible to satisfy a
/// caller-claim — i.e., the audit only flags when a backticked
/// caller identifier appears in NONE of these files (outside rustdoc).
pub const WORKSPACE_RS_ROOTS: &[&str] = &["crates", "examples", "tests", "xtask"];

/// One audit finding — a rustdoc caller-claim whose cited caller
/// does not appear in workspace code.
#[derive(Debug, Clone)]
pub struct CrossCrateFinding {
    /// The source file containing the rustdoc claim, workspace-relative.
    pub file: PathBuf,
    /// 1-based line number of the rustdoc line containing the
    /// caller-claim phrase.
    pub line: usize,
    /// The caller-claim phrase that matched (e.g., `"Called by "`).
    pub phrase: String,
    /// The full rustdoc line content (trimmed; `///` stripped).
    pub line_content: String,
    /// The backticked caller identifier extracted (verbatim).
    pub caller_identifier: String,
    /// The bare name (last path segment, generics + `()` stripped) used
    /// for the workspace search.
    pub caller_bare_name: String,
    /// Human-readable rationale.
    pub rationale: String,
}

/// Per-scope audit verdict.
#[derive(Debug, Default)]
pub struct CrossCrateAuditReport {
    /// Caller-claim findings: rustdoc that names a caller not present
    /// in workspace code.
    pub findings: Vec<CrossCrateFinding>,
    /// Rustdoc blocks that contained a caller-claim phrase AND had an
    /// active `// V27-OK:` escape — reported for transparency.
    pub escapes_present: Vec<EscapeRecord>,
    /// Rustdoc blocks that contained a caller-claim phrase whose
    /// cited caller WAS found in workspace code (clean).
    pub clean_caller_claims: usize,
    /// Files scanned across all configured scope directories.
    pub files_scanned: usize,
}

/// One escape record for transparency reporting.
#[derive(Debug, Clone)]
pub struct EscapeRecord {
    /// Source file, workspace-relative.
    pub file: PathBuf,
    /// 1-based line of the caller-claim that the escape exempts.
    pub line: usize,
}

impl CrossCrateAuditReport {
    /// True iff the audit found NO flagged caller-claims.
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }
}

/// One scope the audit walks.
///
/// Maps the human-readable scope name (`"L1"`, `"L2"`, `"L4"`, `"L6"`)
/// to its scan directories AND/OR scan files. `run` dispatches by
/// parsing the comma-separated `--scope` CLI flag and looking up each
/// token.
///
/// **Dirs vs files (P3.3.13b-2):** L1, L2, L4 are dir-scoped (the entire
/// `src/` directory of a self-contained crate is in scope). L6 is
/// file-scoped because the L6 surface is a SUBSET of
/// `crates/openapp-widget/src/` (the crate spans L3 + L6). A scope may
/// declare both — `audit_scope` walks dirs first, then individual files.
#[derive(Debug, Clone, Copy)]
pub struct Scope {
    /// Human-readable scope name (matches the `--scope` flag token).
    pub name: &'static str,
    /// Workspace-relative scan directories. May be empty when only
    /// `Self::scan_files` is populated.
    pub scan_dirs: &'static [&'static str],
    /// Workspace-relative scan FILES (P3.3.13b-2). Used when the scope's
    /// surface is a subset of a multi-layer crate. May be empty when
    /// only `Self::scan_dirs` is populated.
    pub scan_files: &'static [&'static str],
}

/// The scopes supported by the cross-crate audit.
///
/// - **L1** (P3.3.13b-1) — `crates/openapp-signals/src/` (signals).
/// - **L2** (P3.3.13b-1) — `crates/openapp-style/src/` (style/theme).
/// - **L4** (P3.3.13b-2) — `crates/openapp-layout/src/` (BoxConstraints,
///   LayoutCtx, taffy integration).
/// - **L6** (P3.3.13b-2) — event/focus dispatch surfaces inside
///   `crates/openapp-widget/src/` (file allowlist per `SCAN_FILES_L6`).
/// - **L7** (P3.3.13b-3) — `crates/openapp-platform/src/` (NSApp /
///   EventLoop / AppKit bridge, clipboard, dialog, accessibility, IME
///   registry, find-bar registry, window handles, event translation).
/// - **L8** (P3.3.13b-3) — umbrella `crates/openapp/src/` (dir-scoped)
///   plus v0.1 user-binary examples (file-scoped per
///   `SCAN_FILES_L8_EXAMPLES`). The scope declares BOTH `scan_dirs` and
///   `scan_files` (audited via `audit_scope`).
///
/// With L7+L8 landed the D13 row of TEST_MATRIX.md §4 is structurally
/// closed (all 8 cells covered).
pub const SUPPORTED_SCOPES: &[Scope] = &[
    Scope {
        name: "L1",
        scan_dirs: SCAN_DIRS_L1,
        scan_files: &[],
    },
    Scope {
        name: "L2",
        scan_dirs: SCAN_DIRS_L2,
        scan_files: &[],
    },
    Scope {
        name: "L4",
        scan_dirs: SCAN_DIRS_L4,
        scan_files: &[],
    },
    Scope {
        name: "L6",
        scan_dirs: &[],
        scan_files: SCAN_FILES_L6,
    },
    Scope {
        name: "L7",
        scan_dirs: SCAN_DIRS_L7,
        scan_files: &[],
    },
    Scope {
        name: "L8",
        scan_dirs: SCAN_DIRS_L8_UMBRELLA,
        scan_files: SCAN_FILES_L8_EXAMPLES,
    },
];

// =============================================================================
// PRIMITIVES — rustdoc block extraction + caller-claim parsing
// =============================================================================

/// A rustdoc block extracted from a source file.
#[derive(Debug, Clone)]
pub struct RustdocBlock {
    /// 1-based source line where the block STARTS (first `///` line).
    pub start_line: usize,
    /// 1-based source line where the block ENDS (last `///` line).
    pub end_line: usize,
    /// Rustdoc lines in source order, `///` stripped, leading-space
    /// stripped (parallel to `Self::line_numbers`).
    pub lines: Vec<String>,
    /// 1-based source line numbers parallel to `Self::lines`.
    pub line_numbers: Vec<usize>,
}

/// Extract every contiguous `///` rustdoc block from `source`.
///
/// Blocks separated by non-`///` lines are emitted as separate
/// blocks. `//!` (module-level) lines are NOT included — the audit
/// targets item-level rustdoc which can name a production caller.
pub fn extract_rustdoc_blocks(source: &str) -> Vec<RustdocBlock> {
    let mut blocks: Vec<RustdocBlock> = Vec::new();
    let mut current: Option<RustdocBlock> = None;

    for (i, raw) in source.lines().enumerate() {
        let lineno = i + 1;
        let trimmed = raw.trim_start();
        if let Some(rest) = trimmed.strip_prefix("///") {
            let after = rest.strip_prefix(' ').unwrap_or(rest);
            if let Some(blk) = current.as_mut() {
                blk.end_line = lineno;
                blk.lines.push(after.to_string());
                blk.line_numbers.push(lineno);
            } else {
                current = Some(RustdocBlock {
                    start_line: lineno,
                    end_line: lineno,
                    lines: vec![after.to_string()],
                    line_numbers: vec![lineno],
                });
            }
        } else if let Some(blk) = current.take() {
            blocks.push(blk);
        }
    }
    if let Some(blk) = current.take() {
        blocks.push(blk);
    }
    blocks
}

/// Find the FIRST caller-claim phrase in `block` and parse the first
/// backticked identifier following the phrase (same line OR a
/// subsequent rustdoc line in the same block).
///
/// Returns `None` when no caller-claim phrase is present OR when the
/// phrase is present but no backticked identifier follows in the
/// block.
pub fn find_caller_claim(block: &RustdocBlock) -> Option<CallerClaim> {
    for (idx, line) in block.lines.iter().enumerate() {
        for phrase in CALLER_CLAIM_PHRASES {
            if let Some(pos) = line.find(phrase) {
                let after = &line[pos + phrase.len()..];
                // Look for the first backtick on this line OR the next
                // non-empty rustdoc line within the block.
                if let Some(ident) = parse_first_backticked(after) {
                    return Some(CallerClaim {
                        phrase: (*phrase).to_string(),
                        line_content: line.trim().to_string(),
                        line_number: block.line_numbers[idx],
                        identifier: ident,
                    });
                }
                // Scan subsequent lines (up to 3 ahead) for the
                // backtick.
                for follow_idx in (idx + 1)..(idx + 4).min(block.lines.len()) {
                    let follow = &block.lines[follow_idx];
                    if let Some(ident) = parse_first_backticked(follow) {
                        return Some(CallerClaim {
                            phrase: (*phrase).to_string(),
                            line_content: line.trim().to_string(),
                            line_number: block.line_numbers[idx],
                            identifier: ident,
                        });
                    }
                }
                // Phrase present but no backticked identifier — skip
                // (don't try later phrases on the same line).
                break;
            }
        }
    }
    None
}

/// A caller-claim parsed from a rustdoc block.
#[derive(Debug, Clone)]
pub struct CallerClaim {
    /// The matched caller-claim phrase.
    pub phrase: String,
    /// The line content (trimmed).
    pub line_content: String,
    /// 1-based line number of the phrase.
    pub line_number: usize,
    /// The backticked identifier extracted (verbatim, including
    /// `::` / `()` / generics).
    pub identifier: String,
}

/// Parse the first backticked identifier in `s` — the substring
/// between the first `` ` `` and the next `` ` ``.
///
/// Returns `None` if `s` does not contain a closed `` `...` `` span
/// or the span is empty.
pub fn parse_first_backticked(s: &str) -> Option<String> {
    let start = s.find('`')?;
    let rest = &s[start + 1..];
    let end = rest.find('`')?;
    let ident = &rest[..end];
    if ident.is_empty() {
        return None;
    }
    Some(ident.to_string())
}

/// Reduce a backticked rustdoc identifier to its bare "last segment"
/// name for the workspace-search.
///
/// Strips:
/// - trailing `()` (e.g., `foo()` → `foo`).
/// - generics `<...>` (e.g., `Signal<T>` → `Signal`).
/// - everything before the final `::` (e.g., `crate::module::foo` → `foo`).
/// - whitespace + leading `&` / `*` reference markers.
///
/// Returns the bare-name string. Empty string when the input
/// degenerates (caller should treat empty as "skip the claim").
pub fn extract_caller_bare_name(identifier: &str) -> String {
    let mut s = identifier.trim();
    while let Some(stripped) = s.strip_prefix('&').or_else(|| s.strip_prefix('*')) {
        s = stripped.trim();
    }
    // Strip generics `<...>` — drop everything from the first '<' to
    // the last '>'.
    let s = match s.find('<') {
        Some(lt) => &s[..lt],
        None => s,
    };
    let s = s.trim_end_matches("()");
    // Take last `::` segment.
    let bare = match s.rfind("::") {
        Some(pos) => &s[pos + 2..],
        None => s,
    };
    bare.trim().to_string()
}

// =============================================================================
// WORKSPACE-SEARCH — verify a caller exists in production code
// =============================================================================

/// True iff `bare_name` appears in at least ONE workspace `.rs` file
/// (outside `exclude_file`) on a line that does NOT start with `///`
/// or `//!`.
///
/// `bare_name` is searched as a substring; case-sensitive. The check
/// is whole-word via
/// `crate::audit_rustdoc::contains_whole_word`-style boundary
/// checks (re-implemented here on the lowercased single-line input
/// because rustdoc identifiers are case-sensitive but the boundary
/// rule is the same).
///
/// `workspace_root` is the directory containing
/// `WORKSPACE_RS_ROOTS` subdirs.
pub fn caller_exists_in_workspace(
    workspace_root: &Path,
    bare_name: &str,
    exclude_file: &Path,
) -> io::Result<bool> {
    if bare_name.is_empty() {
        // Degenerate identifier; treat as "exists" so we don't flag
        // a malformed rustdoc claim — false-positive avoidance per
        // V-27 conservative tuning.
        return Ok(true);
    }
    // Hyphenated crate names are Cargo identities, not Rust identifiers.
    if bare_name.contains('-') {
        let roster = crate::roster::load(workspace_root)?;
        let defining = roster
            .members
            .iter()
            .filter(|member| exclude_file.starts_with(&member.directory))
            .max_by_key(|member| member.directory.components().count());
        return Ok(roster.metadata["packages"]
            .as_array()
            .expect("validated packages")
            .iter()
            .any(|package| {
                package["name"] == bare_name
                    && package["dependencies"]
                        .as_array()
                        .is_some_and(|dependencies| {
                            dependencies.iter().any(|dependency| {
                                defining.is_some_and(|member| dependency["name"] == member.name)
                                    && dependency["kind"].is_null()
                            })
                        })
            }));
    }
    let mut files: Vec<PathBuf> = Vec::new();
    for root in WORKSPACE_RS_ROOTS {
        let dir = workspace_root.join(root);
        if dir.is_dir() {
            collect_rs_files(&dir, &mut files)?;
        }
    }
    files.sort();
    for file in &files {
        if same_path(file, exclude_file) {
            continue;
        }
        let source = crate::walk::read_source(file)?;
        for line in source.code().lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("///") || trimmed.starts_with("//!") {
                continue;
            }
            if line_contains_whole_word(line, bare_name) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// True iff `line` contains `needle` as a whole word
/// (case-sensitive). Mirrors
/// `crate::audit_rustdoc::contains_whole_word` but operates on the
/// raw line WITHOUT lowercasing — caller identifiers are
/// case-sensitive.
pub fn line_contains_whole_word(line: &str, needle: &str) -> bool {
    let mut search_from = 0;
    while let Some(idx) = line[search_from..].find(needle) {
        let abs = search_from + idx;
        let end = abs + needle.len();
        let before_ok = abs == 0
            || !line
                .as_bytes()
                .get(abs - 1)
                .map(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .unwrap_or(false);
        let after_ok = end >= line.len()
            || !line
                .as_bytes()
                .get(end)
                .map(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .unwrap_or(false);
        if before_ok && after_ok {
            return true;
        }
        search_from = abs + needle.len().max(1);
        if search_from >= line.len() {
            break;
        }
    }
    false
}

/// Path-equality comparison; canonicalizes when possible, falls back
/// to lexical equality.
fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

/// Recursively collect `.rs` files under `dir` into `out`. Same shape
/// as `crate::audit_rustdoc`'s `collect_rs_files` (the function is
/// private over there; this is a sibling-module reimplementation —
/// trivial enough to avoid a cross-module re-export churn).
fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    crate::roster::collect_rs_files(dir, out)
}

// =============================================================================
// AUDIT — per-scope entry point
// =============================================================================

/// Audit one scope under `workspace_root`.
///
/// Walks every `.rs` file under the scope's `scan_dirs` AND every file
/// in the scope's `scan_files` allowlist (P3.3.13b-2 extension),
/// extracts rustdoc blocks, parses caller-claims, and verifies each
/// cited caller exists in the workspace.
///
/// # Errors
///
/// Returns an `io::Error` when a scan dir is missing, a scan file is
/// missing, or a source file is unreadable.
pub fn audit_scope(workspace_root: &Path, scope: &Scope) -> io::Result<CrossCrateAuditReport> {
    let mut report = CrossCrateAuditReport::default();
    let mut files: Vec<PathBuf> = Vec::new();
    for dir in scope.scan_dirs {
        let dir_path = workspace_root.join(dir);
        if !dir_path.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "[audit-rustdoc-cross-crate] scan directory missing: {} \
                     (workspace_root: {}, scope: {})",
                    dir_path.display(),
                    workspace_root.display(),
                    scope.name,
                ),
            ));
        }
        collect_rs_files(&dir_path, &mut files)?;
    }
    // P3.3.13b-2 — scan-files allowlist (used by L6 to scope event/focus
    // surfaces inside the multi-layer `crates/openapp-widget/src/` crate).
    for file in scope.scan_files {
        let file_path = workspace_root.join(file);
        if !file_path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "[audit-rustdoc-cross-crate] scan file missing: {} \
                     (workspace_root: {}, scope: {})",
                    file_path.display(),
                    workspace_root.display(),
                    scope.name,
                ),
            ));
        }
        files.push(file_path);
    }
    files.sort();
    files.dedup();
    report.files_scanned = files.len();

    for file in &files {
        audit_one_file(workspace_root, file, &mut report)?;
    }
    Ok(report)
}

/// Audit a single source file — extract blocks, find caller-claims,
/// verify the cited callers exist, append findings.
fn audit_one_file(
    workspace_root: &Path,
    file: &Path,
    report: &mut CrossCrateAuditReport,
) -> io::Result<()> {
    let source = fs::read_to_string(file)?;
    let blocks = extract_rustdoc_blocks(&source);
    for block in &blocks {
        let Some(claim) = find_caller_claim(block) else {
            continue;
        };

        let block_joined = block.lines.join("\n");
        if is_v27_ok_escape_present(&block_joined) {
            report.escapes_present.push(EscapeRecord {
                file: workspace_relative(file, workspace_root),
                line: claim.line_number,
            });
            continue;
        }

        let bare = extract_caller_bare_name(&claim.identifier);
        let exists = caller_exists_in_workspace(workspace_root, &bare, file)?;
        if exists {
            report.clean_caller_claims += 1;
            continue;
        }

        report.findings.push(CrossCrateFinding {
            file: workspace_relative(file, workspace_root),
            line: claim.line_number,
            phrase: claim.phrase,
            line_content: claim.line_content,
            caller_identifier: claim.identifier,
            caller_bare_name: bare,
            rationale: "rustdoc names a production caller via a caller-claim phrase \
                        (`Called by`, `Production callers:`, etc.) but the cited \
                        identifier does not appear as a whole-word match in any \
                        non-rustdoc line in the workspace .rs corpus outside this \
                        source file"
                .to_string(),
        });
    }
    Ok(())
}

/// Convert `file` to a workspace-relative path; returns `file` if the
/// prefix does not match.
fn workspace_relative(file: &Path, workspace_root: &Path) -> PathBuf {
    file.strip_prefix(workspace_root)
        .unwrap_or(file)
        .to_path_buf()
}

// =============================================================================
// REPORTING + CLI entry point
// =============================================================================

/// Print a `CrossCrateAuditReport` to stderr.
pub fn print_report(scope_name: &str, report: &CrossCrateAuditReport) {
    eprintln!(
        "[audit-rustdoc-cross-crate] scope={scope_name}  files_scanned={}  \
         clean_claims={}  escapes={}  flagged={}",
        report.files_scanned,
        report.clean_caller_claims,
        report.escapes_present.len(),
        report.findings.len(),
    );
    if !report.escapes_present.is_empty() {
        eprintln!(
            "[audit-rustdoc-cross-crate] {} caller-claim block(s) exempt via `// {}` escape:",
            report.escapes_present.len(),
            ESCAPE_MARKER,
        );
        for e in &report.escapes_present {
            eprintln!("  - {}:{}", e.file.display(), e.line);
        }
    }
    if report.findings.is_empty() {
        eprintln!("[audit-rustdoc-cross-crate] scope={scope_name} PASS — no flagged claims");
        return;
    }
    eprintln!(
        "[audit-rustdoc-cross-crate] scope={scope_name} FLAGGED — {} finding(s):",
        report.findings.len()
    );
    for f in &report.findings {
        eprintln!();
        eprintln!("  - {}:{}", f.file.display(), f.line);
        eprintln!("    phrase: {:?}", f.phrase);
        eprintln!("    line: {}", f.line_content);
        eprintln!(
            "    caller identifier: `{}`  (bare name: `{}`)",
            f.caller_identifier, f.caller_bare_name
        );
        eprintln!("    rationale: {}", f.rationale);
    }
    eprintln!();
    eprintln!(
        "[audit-rustdoc-cross-crate] To fix: either (a) update the rustdoc to cite a \
         real production caller, OR (b) restore the missing caller in production code, \
         OR (c) add a `// V27-OK: <reason>` escape comment in the rustdoc block citing \
         the closure card."
    );
}

/// Parse the `--scope=L1,L2` CLI argument into a slice of supported
/// `Scope` entries.
///
/// `"all"` expands to every entry in `SUPPORTED_SCOPES`. Unknown
/// scope tokens cause an error.
pub fn parse_scope_arg(arg: &str) -> Result<Vec<&'static Scope>, String> {
    if arg.eq_ignore_ascii_case("all") {
        return Ok(SUPPORTED_SCOPES.iter().collect());
    }
    let mut out: Vec<&'static Scope> = Vec::new();
    for token in arg.split(',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        match SUPPORTED_SCOPES
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(token))
        {
            Some(s) => out.push(s),
            None => {
                return Err(format!(
                    "unknown scope token `{token}`; supported: {}",
                    supported_scope_names()
                ));
            }
        }
    }
    if out.is_empty() {
        return Err(format!(
            "no scope tokens parsed from `{arg}`; supported: {}",
            supported_scope_names()
        ));
    }
    Ok(out)
}

fn supported_scope_names() -> String {
    let names: Vec<&str> = SUPPORTED_SCOPES.iter().map(|s| s.name).collect();
    names.join(", ") + ", all"
}

/// Run the audit + print + return a process-exit-style code.
///
/// **Ship-gate semantics (mirrors P3.3.13a-2):** flagged findings BLOCK
/// the build. The function exits non-zero on findings AND on any
/// IO / config error.
///
/// - `0` — no flagged findings across all selected scopes.
/// - `1` — one or more findings across at least one scope.
/// - `2` — config / IO error (missing scan dir, unreadable source,
///   unknown scope token).
///
/// `args` should be the full process argv (or argv[2..] when called
/// from the dispatcher). The function looks for `--scope=<list>`
/// and defaults to `"all"` when absent.
pub fn run(workspace_root: &Path, args: &[String]) -> i32 {
    let scope_arg = parse_scope_arg_from_argv(args);
    let scopes = match parse_scope_arg(&scope_arg) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[audit-rustdoc-cross-crate] ERROR: {e}");
            return 2;
        }
    };

    let mut overall_clean = true;
    for scope in &scopes {
        match audit_scope(workspace_root, scope) {
            Ok(report) => {
                print_report(scope.name, &report);
                if !report.is_clean() {
                    overall_clean = false;
                }
            }
            Err(e) => {
                eprintln!(
                    "[audit-rustdoc-cross-crate] ERROR (scope={}): {e}",
                    scope.name
                );
                return 2;
            }
        }
    }
    if overall_clean {
        0
    } else {
        1
    }
}

/// Pull `--scope=<list>` out of `args`. Default `"all"` when absent.
///
/// Accepts both `--scope=L1,L2` and `--scope L1,L2` forms.
pub fn parse_scope_arg_from_argv(args: &[String]) -> String {
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        if let Some(rest) = a.strip_prefix("--scope=") {
            return rest.to_string();
        }
        if a == "--scope" {
            if let Some(next) = iter.next() {
                return next.clone();
            }
        }
    }
    "all".to_string()
}

/// Resolve the workspace root from `CARGO_MANIFEST_DIR` (same
/// strategy as `crate::audit_rustdoc::resolve_workspace_root`).
pub fn resolve_workspace_root() -> PathBuf {
    crate::walk::resolve_workspace_root()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_first_backticked_basic() {
        assert_eq!(
            parse_first_backticked("Called by `foo::bar`."),
            Some("foo::bar".to_string())
        );
        assert_eq!(
            parse_first_backticked("nothing here"),
            None,
            "no backticks → None"
        );
        assert_eq!(
            parse_first_backticked("trailing `unclosed"),
            None,
            "unterminated backtick → None"
        );
        assert_eq!(
            parse_first_backticked("first `a` then `b`"),
            Some("a".to_string()),
            "first backtick span wins"
        );
    }

    #[test]
    fn extract_bare_name_strips_segments() {
        assert_eq!(extract_caller_bare_name("foo"), "foo");
        assert_eq!(extract_caller_bare_name("foo()"), "foo");
        assert_eq!(extract_caller_bare_name("crate::module::foo"), "foo");
        assert_eq!(extract_caller_bare_name("Signal<T>"), "Signal");
        assert_eq!(extract_caller_bare_name("Vec<HashMap<String, u32>>"), "Vec");
        assert_eq!(extract_caller_bare_name("a::b::c::d()"), "d");
        assert_eq!(extract_caller_bare_name("&mut Foo"), "mut Foo");
    }

    #[test]
    fn extract_rustdoc_blocks_basic() {
        let source = "\
/// Block A line 1.
/// Block A line 2.
pub struct A;

/// Block B line 1.
pub fn b() {}
";
        let blocks = extract_rustdoc_blocks(source);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].lines.len(), 2);
        assert_eq!(blocks[0].lines[0], "Block A line 1.");
        assert_eq!(blocks[1].lines[0], "Block B line 1.");
    }

    #[test]
    fn find_caller_claim_on_same_line() {
        let block = RustdocBlock {
            start_line: 1,
            end_line: 1,
            lines: vec!["Called by `crate::widget::drop_handler`.".to_string()],
            line_numbers: vec![1],
        };
        let claim = find_caller_claim(&block).expect("claim must parse");
        assert_eq!(claim.phrase, "Called by ");
        assert_eq!(claim.identifier, "crate::widget::drop_handler");
    }

    #[test]
    fn find_caller_claim_on_next_line() {
        let block = RustdocBlock {
            start_line: 1,
            end_line: 3,
            lines: vec![
                "Production callers:".to_string(),
                "".to_string(),
                "  `widget_runtime::install`.".to_string(),
            ],
            line_numbers: vec![1, 2, 3],
        };
        let claim = find_caller_claim(&block).expect("claim must parse");
        assert_eq!(claim.phrase, "Production callers:");
        assert_eq!(claim.identifier, "widget_runtime::install");
    }

    #[test]
    fn find_caller_claim_returns_none_without_phrase() {
        let block = RustdocBlock {
            start_line: 1,
            end_line: 1,
            lines: vec!["Just a regular description.".to_string()],
            line_numbers: vec![1],
        };
        assert!(find_caller_claim(&block).is_none());
    }

    #[test]
    fn find_caller_claim_returns_none_phrase_without_backticks() {
        let block = RustdocBlock {
            start_line: 1,
            end_line: 1,
            lines: vec!["Called by the widget runtime.".to_string()],
            line_numbers: vec![1],
        };
        assert!(
            find_caller_claim(&block).is_none(),
            "phrase without a backticked identifier is too fuzzy to flag — \
             V-27 conservative tuning"
        );
    }

    #[test]
    fn line_contains_whole_word_basic() {
        assert!(line_contains_whole_word("call foo();", "foo"));
        assert!(!line_contains_whole_word("call food();", "foo"));
        assert!(line_contains_whole_word("Foo::bar", "Foo"));
        assert!(line_contains_whole_word("(foo)", "foo"));
        assert!(!line_contains_whole_word("_foo_", "foo"));
    }

    #[test]
    fn parse_scope_arg_parses_csv() {
        let scopes = parse_scope_arg("L1,L2").unwrap();
        assert_eq!(scopes.len(), 2);
        assert_eq!(scopes[0].name, "L1");
        assert_eq!(scopes[1].name, "L2");
    }

    #[test]
    fn parse_scope_arg_parses_l4_l6_csv() {
        // P3.3.13b-2 — L4 + L6 scope tokens land alongside L1+L2.
        let scopes = parse_scope_arg("L4,L6").unwrap();
        assert_eq!(scopes.len(), 2);
        assert_eq!(scopes[0].name, "L4");
        assert_eq!(scopes[1].name, "L6");
    }

    #[test]
    fn parse_scope_arg_all_expands() {
        let scopes = parse_scope_arg("all").unwrap();
        assert_eq!(scopes.len(), SUPPORTED_SCOPES.len());
        // After P3.3.13b-3, SUPPORTED_SCOPES enumerates L1, L2, L4, L6,
        // L7, L8 — the D13 row of TEST_MATRIX.md §4 is structurally
        // closed.
        assert_eq!(SUPPORTED_SCOPES.len(), 6);
    }

    #[test]
    fn parse_scope_arg_parses_l7_l8_csv() {
        // P3.3.13b-3 — L7 + L8 scope tokens land alongside L1+L2+L4+L6.
        let scopes = parse_scope_arg("L7,L8").unwrap();
        assert_eq!(scopes.len(), 2);
        assert_eq!(scopes[0].name, "L7");
        assert_eq!(scopes[1].name, "L8");
    }

    #[test]
    fn supported_scopes_include_l7_dir_scoped_and_l8_mixed() {
        // P3.3.13b-3 — pin the dir/file shape per scope:
        // L7 is dir-scoped over crates/openapp-platform/src/ (the
        // platform crate is self-contained at L7).
        // L8 is MIXED: dir-scoped over crates/openapp/src/ (umbrella
        // façade) PLUS file-scoped over the v0.1 example main.rs
        // entries via SCAN_FILES_L8_EXAMPLES.
        let l7 = SUPPORTED_SCOPES.iter().find(|s| s.name == "L7").unwrap();
        let l8 = SUPPORTED_SCOPES.iter().find(|s| s.name == "L8").unwrap();
        assert!(!l7.scan_dirs.is_empty() && l7.scan_files.is_empty());
        assert!(!l8.scan_dirs.is_empty() && !l8.scan_files.is_empty());
        // L7 dir-scope must include the platform crate.
        assert!(l7
            .scan_dirs
            .iter()
            .any(|d| d.ends_with("openapp-platform/src")));
        // L8 dir-scope must include the umbrella crate.
        assert!(l8.scan_dirs.iter().any(|d| d.ends_with("openapp/src")));
        // L8 file allowlist must enumerate every v0.1 example main.rs.
        assert!(l8
            .scan_files
            .iter()
            .any(|f| f.ends_with("counter/src/main.rs")));
        assert!(l8
            .scan_files
            .iter()
            .any(|f| f.ends_with("hello-window/src/main.rs")));
        assert!(l8
            .scan_files
            .iter()
            .any(|f| f.ends_with("multi-window-counter/src/main.rs")));
        assert!(l8
            .scan_files
            .iter()
            .any(|f| f.ends_with("text-playground/src/main.rs")));
        assert!(l8
            .scan_files
            .iter()
            .any(|f| f.ends_with("todo/src/main.rs")));
        assert!(l8.scan_files.iter().any(|f| f.ends_with("todo/src/lib.rs")));
        assert!(l8
            .scan_files
            .iter()
            .any(|f| f.ends_with("widget-showcase/src/main.rs")));
    }

    #[test]
    fn parse_scope_arg_rejects_unknown() {
        assert!(parse_scope_arg("L99").is_err());
        assert!(parse_scope_arg("").is_err());
    }

    #[test]
    fn supported_scopes_include_l4_dir_scoped_and_l6_file_scoped() {
        // P3.3.13b-2 — pin the dir/file shape per scope:
        // L1, L2, L4 are dir-scoped; L6 is file-scoped (subset of
        // crates/openapp-widget/src/).
        let l1 = SUPPORTED_SCOPES.iter().find(|s| s.name == "L1").unwrap();
        let l2 = SUPPORTED_SCOPES.iter().find(|s| s.name == "L2").unwrap();
        let l4 = SUPPORTED_SCOPES.iter().find(|s| s.name == "L4").unwrap();
        let l6 = SUPPORTED_SCOPES.iter().find(|s| s.name == "L6").unwrap();
        assert!(!l1.scan_dirs.is_empty() && l1.scan_files.is_empty());
        assert!(!l2.scan_dirs.is_empty() && l2.scan_files.is_empty());
        assert!(!l4.scan_dirs.is_empty() && l4.scan_files.is_empty());
        assert!(l6.scan_dirs.is_empty() && !l6.scan_files.is_empty());
        // L6 allowlist must cover the load-bearing event/focus files.
        assert!(l6.scan_files.iter().any(|f| f.ends_with("dispatch.rs")));
        assert!(l6.scan_files.iter().any(|f| f.ends_with("focus.rs")));
        assert!(l6.scan_files.iter().any(|f| f.ends_with("event.rs")));
    }

    #[test]
    fn parse_scope_arg_from_argv_handles_eq_form() {
        let args = vec!["--scope=L1".to_string()];
        assert_eq!(parse_scope_arg_from_argv(&args), "L1");
    }

    #[test]
    fn parse_scope_arg_from_argv_handles_space_form() {
        let args = vec!["--scope".to_string(), "L1,L2".to_string()];
        assert_eq!(parse_scope_arg_from_argv(&args), "L1,L2");
    }

    #[test]
    fn parse_scope_arg_from_argv_default_all() {
        let args: Vec<String> = vec![];
        assert_eq!(parse_scope_arg_from_argv(&args), "all");
    }

    #[test]
    fn audit_report_is_clean_iff_findings_empty() {
        // Ship-gate predicate mirror of audit_rustdoc::AuditReport.
        let mut r = CrossCrateAuditReport::default();
        assert!(r.is_clean());
        r.clean_caller_claims = 5;
        assert!(r.is_clean(), "clean claims do not flip is_clean()");
        r.escapes_present.push(EscapeRecord {
            file: PathBuf::from("crates/openapp-signals/src/runtime.rs"),
            line: 357,
        });
        assert!(r.is_clean(), "escapes do not flip is_clean()");
        r.findings.push(CrossCrateFinding {
            file: PathBuf::from("crates/openapp-signals/src/runtime.rs"),
            line: 357,
            phrase: "Called by ".to_string(),
            line_content: "Called by `ghost_caller`.".to_string(),
            caller_identifier: "ghost_caller".to_string(),
            caller_bare_name: "ghost_caller".to_string(),
            rationale: "synthetic".to_string(),
        });
        assert!(!r.is_clean(), "any finding flips is_clean() → false");
    }
}
