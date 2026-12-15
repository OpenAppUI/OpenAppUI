//! `cargo xtask audit-ap11` — Anti-Pattern #11 "shipped-but-unwired"
//! audit tool. Foundation landed under P3.3.4a; consumer integration +
//! scope extension + marker support landed under **P3.3.4b** (D4×L7
//! closure carrier).
//!
//! ## What this tool produces
//!
//! For every NEW `pub fn` / `pub struct` / `pub trait` / `pub enum`
//! introduced under `crates/openapp-*/src/` since the last
//! `phase-N-shipped` tag, report whether it has any reference inside
//! the **production-reachable surfaces** the AP#11 BINDING cares about:
//!
//! - `examples/*/src/**/*.rs` and `crates/openapp-*/examples/**/*.rs` — executable examples
//! - `tests/phase*.rs` — workspace-root cross-crate phase ship-gates
//! - `tests/v23_*.rs` — V-23 user-binary smoke harness consumers
//!   (added under P3.3.4b — `tests/v23_todo_user_binary.rs` is the
//!   first carrier; future per-binary V-23 files follow the same name
//!   prefix)
//! - `crates/openapp-*/src/**/*.rs` — cross-crate AND same-crate
//!   framework callers, INCLUDING the surface's own defining file (so a
//!   `pub fn` in `openapp-platform/src/app.rs` called by `run_app` in
//!   the SAME `app.rs` counts as wired). The definition line itself
//!   matches the fixed-string token (the `pub fn <name>` text contains
//!   `<name>`), so the post-grep accounting subtracts the single
//!   self-reference of the definition: a count of ≥2 in the framework
//!   scope means "at least one caller exists in addition to the
//!   definition site." See `count_refs` for the bookkeeping. **(Fix A
//!   under P3.3.4b-fix2 — pre-fix2 the scope EXCLUDED the defining
//!   file, which produced false-positive UNWIRED verdicts on private-
//!   helper-called-from-same-file diagnostics like
//!   `name_event_loop_init_failure` consumed by `run_app` in the same
//!   `app.rs`.)**
//! - `crates/openapp-*/tests/**/*.rs` + `crates/openapp/tests/**/*.rs`
//!   — crate-local integration tests that exercise `#[cfg(any(test, feature = "__test-support"))]`-gated
//!   public surfaces. The crate-local test IS the production-equivalent
//!   caller for cfg-gated diagnostic helpers (e.g., the
//!   `require_event_loop_construction_succeeded` panic-shape pin
//!   consumed from `crates/openapp-platform/tests/seam_d2_l7_*.rs`).
//!   **(Fix B under P3.3.4b-fix2 — pre-fix2 the audit scanned ONLY
//!   workspace-root `tests/phase*.rs` + `tests/v23_*.rs` for callers,
//!   which produced false-positive UNWIRED verdicts on cfg-gated
//!   helpers whose only valid consumer lives in `crates/*/tests/`.)**
//!
//! Identifiers with ZERO references across all four scopes AND no
//! `// AP#11-DEFERRED` opt-out marker are reported as candidate
//! "shipped-but-unwired" surfaces. The maker of the carrier card is
//! then on the hook to either (a) wire a production caller in the same
//! commit, (b) register a §10 deferral per AP#10 with a follow-on card
//! filed (STAFF_GUIDE §"AP#11 v0.1 enumeration COMPLETE (5/5)"), or
//! (c) annotate the `pub fn` with `// AP#11-DEFERRED: <reason>` per
//! the marker discipline below.
//!
//! ## `// AP#11-DEFERRED` marker (P3.3.4b)
//!
//! Some shipped public surfaces are forward-looking: they ship as the
//! documented API of a harness (e.g., the V-23 `HeadlessHarness` ships
//! ~11 inspection helpers; the V-23 observations landed by P3.3.1 only
//! exercised a subset). Rather than fail the audit OR force a
//! synthetic test caller, the maker can annotate the `pub fn` line
//! with:
//!
//! ```text
//! // AP#11-DEFERRED: <one-line reason, e.g. "hi-DPI V-23 obs follow-on">
//! pub fn with_scale_factor(...) -> Self { ... }
//! ```
//!
//! The audit detects the marker on the diff line IMMEDIATELY preceding
//! the `pub` line in the same hunk and routes the surface into a
//! third bucket — `DEFERRED` — that does NOT fail the verdict but IS
//! listed in the report for review. The marker is a load-bearing
//! comment: removing it without wiring a caller flips the surface
//! back to UNWIRED on the next audit run.
//!
//! ## CI integration (P3.3.4b)
//!
//! `tests/phase3_3_audit_ap11.rs` is the ship-gate consumer: it shells
//! out to `cargo xtask audit-ap11` and asserts exit code 0 (PASS). The
//! test is auto-discovered by `cargo test --workspace` and runs in CI
//! per the standard workflow at `.github/workflows/ci.yml`.
//!
//! ## Self-test — canonical 5/5 AP#11 enumeration
//!
//! (Foundation card P3.3.4a wired the canonical-5 surfaces; this
//! section preserves the original framing for context.)
//!
//! Per STAFF_GUIDE §11 the v0.1 5/5 AP#11 enumeration is COMPLETE:
//!
//! | # | Surface | Closure card |
//! |---|---|---|
//! | 1 | `PaintCache` + `SkiaPainter::draw_paragraph_cached` | P1.9.3 |
//! | 2 | `EventCtx::request_focus` | P1.9.1 |
//! | 3 | `FocusManager::focus_next` / `focus_prev` | SA50 / P1.10.0 |
//! | 4 | caret install via `register_text_model` | SA49 |
//! | 5 | `FindBarOverlay::paint` / `hit_test_click` | SA52 / P1.10.9 |
//!
//! The tool runs a SELF-TEST pass: it greps `examples/` + `tests/phase*.rs`
//! for each of these canonical surfaces and reports the count. All five
//! MUST have ≥1 reference (the wired state is the post-v0.1 ship state).
//! Zero references on any of the five would indicate a regression in the
//! wiring; the self-test fails loud.
//!
//! ## Exit codes
//!
//! - `0` — no new unwired surfaces; canonical 5/5 all wired; no
//!   floor-drops; no theme-blind paint bodies.
//! - `1` — at least one new surface with zero references, OR a canonical-5
//!   regression, OR a public-API floor-drop, OR a theme-blind paint body
//!   (the last is ENFORCING as of Phase 4.3 TC.3b — see
//!   `audit_verdict_passes`).
//! - `2` — tool error (git invocation failed, no shipped tag found, etc.).
//!
//! ## P4.20 audit-tool reform (#AUDIT-2) — AST-walker for ghost-token rejection
//!
//! **Pre-P4.20 behaviour.** `count_refs` shelled out to
//! `git grep -F -c -- <token>` across the five wired scopes. Fixed-
//! string substring match could not distinguish a real call site
//! (`view.hit_test_window_point(real_input)`) from a ghost-token reach
//! (`let _ = view.hit_test_window_point(Point { x: -1.0, y: -1.0 });`).
//! Empirical fallout: `examples/scene-editor/src/lib.rs:683-692` reaches
//! `pan_by` / `zoom_at` / `hit_test_window_point` ONLY via ghost-token
//! `let _ = ...` lines; the user-shipped binary is non-functional
//! (#AP11-2) yet the audit reported the surfaces as wired. See
//! `docs/build/phase4/p4-20-audit-tool-reform.md` #AUDIT-2.
//!
//! **Post-P4.20 behaviour.** `count_refs` now parses each scoped
//! source file via `syn::parse_file` and walks the AST with
//! `syn::visit::Visit`. For each candidate reach the walker
//! classifies the enclosing expression context:
//!
//! - **Production caller.** Reach appears in a position that is NOT
//!   the RHS of a `let _` or `let _<name>` binding. Examples:
//!   `let result = foo();`, `bar(foo());`, `foo();` (expression
//!   statement), `if foo() { ... }`, etc.
//! - **Ghost-token reach.** Reach appears as the RHS of a `syn::Local`
//!   (`let <pattern> = <expr>;`) where the pattern is
//!   `syn::Pat::Wild` (`_`) or `syn::Pat::Ident` whose
//!   identifier text starts with `_`. The walker counts these
//!   SEPARATELY and they DO NOT contribute to the wired count.
//!
//! The env-var short-circuit
//! `OPENAPP_AUDIT_AP11_REVERT_TO_TOKEN_GREP=1` falls back to the
//! pre-P4.20 fixed-string scan. It exists solely to support the AP#15
//! RED-test revert protocol
//! (`xtask/tests/misc/audit_witnesses.rs::ap11_audit_rejects_let_underscore_ghost_reach`);
//! production runs MUST NOT set it.
//!
//! ## Limitations (intentional, documented for P3.3.4b)
//!
//! - The surface extractor uses a line-oriented regex over `git diff`
//!   output, not a Rust AST parser. False positives on macro-expanded
//!   `pub fn` are possible; false negatives on multi-line `pub fn`
//!   signatures whose `pub` keyword is on a different line than the
//!   identifier are possible. P3.3.4b may upgrade to `syn`-based AST
//!   parsing if false-positive rate is unacceptable in practice.
//! - **Reference scan (post-P4.20).** Uses `syn`-AST classification
//!   per file (see #AUDIT-2 reform above). Files that fail to parse
//!   (e.g., invalid Rust under a `cfg(test)` shim) fall back silently
//!   to zero-match for that file — log-only, not an error.
//! - The audit scope is `crates/openapp-*/src/**/*.rs`. Tests inside
//!   those crates (`crates/*/tests/`) are scanned for references but
//!   NOT for surface introductions (no `pub fn` in test files satisfies
//!   the AP#11 binding — the binding cares about production-reachable
//!   public surface, not test-only public API).
//! - Doc comments containing `pub fn ...` (e.g., rustdoc snippets) are
//!   filtered out via a prefix check (no leading `//`).
//!
//! ## Audit output shape (machine + human readable)
//!
//! The tool writes a structured report to stdout with two sections:
//!
//! ```text
//! [audit-ap11] baseline tag: phase-3.2-shipped (commit 55f19bc...)
//! [audit-ap11] scanning new public surfaces since baseline...
//! [audit-ap11] N new public surface(s) found in crates/openapp-*/src/
//! [audit-ap11] reference scan: examples/ + tests/phase*.rs
//!
//! UNWIRED (production caller missing — AP#11 candidate):
//!   - <crate>/src/<file>:<line>  pub fn <name>(...)
//!     refs in examples/: 0
//!     refs in tests/phase*.rs: 0
//!
//! WIRED:
//!   - <crate>/src/<file>:<line>  pub fn <name>(...)
//!     refs in examples/: 3
//!     refs in tests/phase*.rs: 1
//!
//! [audit-ap11] self-test — canonical 5/5 AP#11 enumeration:
//!   PaintCache::with_cache_config             refs=N (≥1 required)
//!   EventCtx::request_focus                   refs=N
//!   FocusManager::focus_next                  refs=N
//!   FocusManager::focus_prev                  refs=N
//!   Widget::register_text_model               refs=N
//!   FindBarOverlay::paint                     refs=N
//!
//! [audit-ap11] verdict: PASS | FAIL (k unwired surfaces; canonical j/5)
//! ```

#![deny(missing_docs)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use syn::visit::Visit;

// ─────────────────────────────────────────────────────────────────────
// P4.8-fix2 — floor-drop detector
// ─────────────────────────────────────────────────────────────────────
//
// Detects the `let <ident> = <pub-fn-call>; ... let _ = <ident>;`
// pattern where a public-API construction is immediately floor-dropped
// without any intervening real use. The canonical case is the v0.1 P4.8
// counter pattern (now deleted by P4.8-fix1):
//
//     let counter_menu_def = MenuDef::new("OpenApp", vec![...]);  // line N
//     let _ = counter_menu_def;                                    // line N+M
//
// The audit-ap11 reference scan previously counted the `MenuDef::new`
// invocation as wiring evidence and marked the surface WIRED — but the
// construction's result was never actually consumed by any production
// mount/install/register path. The floor-drop is invisible to a
// reference-only audit; this detector closes the gap by parsing each
// scoped source file with `syn` and walking the AST for the canonical
// `let <ident> = <call>; ... let _ = <ident>;` shape.
//
// # Detector scope
//
// Mirrors the reference-scan scope (per P3.3.4b-fix2):
//
// - `examples/*/src/**/*.rs`
// - `crates/openapp-*/src/**/*.rs`
//
// `tests/*.rs` (phase / v23) + `crates/openapp-*/tests/*.rs` are NOT
// scanned because floor-drops in test bodies are not the AP#11 carrier
// shape this detector targets (tests routinely `let _ = ...` to
// suppress dead-code warnings on intentional side-effect calls; the
// false-positive rate would be too high).
//
// # Heuristic
//
// For each `fn` / `impl fn` body, the visitor walks the statement list
// in order:
//
// 1. On `let <ident> = <expr>;` where `<expr>`'s RHS is a function or
//    method call AND `<ident>` is a NAMED binding (not `_` or `_<name>`),
//    record `(ident, line, call_path)`.
// 2. On `let _ = <other_ident>;` (ghost-pattern binding, RHS is a bare
//    path to `<other_ident>`) where `<other_ident>` was recorded above
//    AND no intervening statement used `<other_ident>`, emit a
//    `FloorDropFinding`.
// 3. Any intervening statement that mentions `<ident>` (in any
//    expression position — call argument, method receiver, struct
//    field, etc.) cancels the floor-drop tracking for that ident.
//
// # Out of scope (v0.1 detector)
//
// - Multi-line constructor expressions whose `<ident>` is not on the
//   first line — the syn AST walker handles these correctly since
//   `syn::Local` is the canonical unit, but the heuristic's "no
//   intervening use" check operates at the statement level only.
// - Shadowing (`let x = ...; let x = ...;`) — the visitor's per-fn
//   HashMap tracks the latest binding, so a later `let _ = x;` flags
//   the most recent construction.
// - Cross-function flows (a `pub fn` constructs + returns a value, a
//   caller floor-drops the return) — out of scope; the detector is
//   intra-function only. Cross-function floor-drops would require
//   inter-procedural analysis, which is a v0.2 detector candidate.

/// One floor-drop finding produced by `scan_source_for_floor_drops`.
#[derive(Debug, Clone)]
pub struct FloorDropFinding {
    /// The public-API surface that constructed the floor-dropped value.
    /// Example: `"MenuDef::new"`, `"Toast::new"`, `"ContextMenuWidget::from_actions"`.
    pub surface: String,
    /// File the construction + floor-drop live in (workspace-relative
    /// when scanned via `scan_workspace_for_floor_drops`; the
    /// fixture-path or empty string when scanned via
    /// `scan_source_for_floor_drops` in self-tests).
    pub file: String,
    /// 1-based line number of the construction (`let <ident> = <call>;`).
    pub construction_line: usize,
    /// 1-based line number of the floor-drop (`let _ = <ident>;`).
    pub discard_line: usize,
    /// The bound identifier — `counter_menu_def` in the canonical case.
    pub ident: String,
}

/// Scan a single source string for floor-drop findings. Used by the
/// self-test fixtures at `xtask/tests/misc/seam_audit_ap11_self_test.rs`.
///
/// Returns an empty Vec if the source fails to parse or if no
/// floor-drops are detected. Files that fail to parse are silently
/// skipped — the audit's reference-scan path has the same fallback
/// shape.
pub fn scan_source_for_floor_drops(source: &str) -> Vec<FloorDropFinding> {
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut visitor = FloorDropVisitor::new(String::new());
    visitor.visit_file(&file);
    visitor.findings
}

/// Scan every file matching the detector's scope globs and aggregate
/// all floor-drop findings. Returns the (possibly empty) Vec.
///
/// Used by `run_with_args` post-baseline scan to surface workspace-
/// wide floor-drops in the audit verdict.
pub fn scan_workspace_for_floor_drops(repo_root: &Path) -> Vec<FloorDropFinding> {
    scan_workspace_for_floor_drops_with(repo_root, &ParsedFiles::new(repo_root))
}

/// [`scan_workspace_for_floor_drops`] over a shared parse cache.
pub fn scan_workspace_for_floor_drops_with(
    repo_root: &Path,
    cache: &ParsedFiles,
) -> Vec<FloorDropFinding> {
    let mut out = Vec::new();
    let globs: &[&str] = &[
        ":(glob)examples/*/src/**/*.rs",
        ":(glob)crates/openapp-*/examples/**/*.rs",
        ":(glob)crates/openapp-*/src/**/*.rs",
        ":(glob)crates/openapp/src/**/*.rs",
    ];
    for rel in list_files(repo_root, globs) {
        let Some(parsed) = cache.get(&rel) else {
            continue;
        };
        let Some(file_ast) = parsed.ast.as_ref() else {
            continue;
        };
        let mut visitor = FloorDropVisitor::new(rel);
        visitor.visit_file(file_ast);
        out.extend(visitor.findings);
    }
    out
}

/// AST visitor that walks function bodies looking for the canonical
/// floor-drop pattern. Per-block state is reset on each block boundary
/// to avoid false positives across `{ ... }` scopes.
struct FloorDropVisitor {
    /// The file path the visitor is associated with (workspace-
    /// relative; empty string for the self-test single-source path).
    file: String,
    /// Aggregated findings.
    findings: Vec<FloorDropFinding>,
}

impl FloorDropVisitor {
    fn new(file: String) -> Self {
        Self {
            file,
            findings: Vec::new(),
        }
    }

    /// Walk a statement list in order, tracking pending floor-drop
    /// candidates per binding.
    ///
    /// A "candidate" is a `let <ident> = <call_expr>;` where:
    /// - `<ident>` is a `syn::Pat::Ident` that does NOT start with `_`
    /// - `<call_expr>` is either a `syn::Expr::Call` or
    ///   `syn::Expr::MethodCall`
    ///
    /// On a subsequent `let _ = <ident_path>;` (ghost-pat with RHS =
    /// bare path to the candidate's ident) with NO intervening use of
    /// `<ident>` in the same statement list, emit a finding.
    ///
    /// Intervening uses are detected by walking each statement's
    /// expression tree with `IdentUseVisitor` and checking whether
    /// the candidate's ident appears.
    fn process_block(&mut self, stmts: &[syn::Stmt]) {
        // Map from ident name → (line, surface-string) of the most
        // recent candidate. A subsequent floor-drop on the same ident
        // consumes the entry; an intervening use cancels it.
        let mut candidates: std::collections::HashMap<String, (usize, String)> =
            std::collections::HashMap::new();

        for stmt in stmts {
            match stmt {
                syn::Stmt::Local(local) => {
                    // Case 1 — ghost-pat floor-drop: `let _ = <ident>;`
                    //   or `let _<name> = <ident>;` whose RHS is a
                    //   bare path to a candidate's ident.
                    if is_ghost_pat(&local.pat) {
                        if let Some(init) = &local.init {
                            if let Some(target_ident) = extract_simple_path_ident(&init.expr) {
                                if let Some((cline, surface)) = candidates.remove(&target_ident) {
                                    let discard_line =
                                        local_line_number(local).unwrap_or(cline.saturating_add(1));
                                    self.findings.push(FloorDropFinding {
                                        surface,
                                        file: self.file.clone(),
                                        construction_line: cline,
                                        discard_line,
                                        ident: target_ident,
                                    });
                                    continue;
                                }
                            }
                        }
                        // Ghost-pat with non-bare-path RHS — not a
                        // floor-drop; fall through to "scan for
                        // intervening uses" below.
                    }

                    // Case 2 — candidate registration:
                    //   `let <ident> = <call_expr>;`
                    if let Some(ident_name) = extract_named_ident(&local.pat) {
                        if let Some(init) = &local.init {
                            if let Some(surface) = extract_call_surface(&init.expr) {
                                let cline = local_line_number(local).unwrap_or(0);
                                candidates.insert(ident_name.clone(), (cline, surface));
                                // Scan the RHS for OTHER intervening
                                // uses (in case the RHS is a multi-arg
                                // call that consumes a prior candidate).
                                scan_uses_and_cancel(&init.expr, &mut candidates, &ident_name);
                                continue;
                            }
                        }
                    }

                    // Fall-through: any other `let` statement scans
                    // for uses and cancels candidates that appear.
                    if let Some(init) = &local.init {
                        scan_uses_and_cancel(&init.expr, &mut candidates, "");
                    }
                }
                syn::Stmt::Expr(e, _) => {
                    // Expression statements — scan for uses + cancel
                    // any candidate the expression touches.
                    scan_uses_and_cancel(e, &mut candidates, "");
                }
                syn::Stmt::Macro(_) => {
                    // Macro statements (`assert_eq!(...)`,
                    // `dbg!(x)`, etc.) — conservatively cancel ALL
                    // candidates because the macro body is opaque to
                    // syn's expression walker. False-positive direction
                    // here is "miss a real floor-drop because a macro
                    // touched the ident", which is conservative
                    // (failing to flag = silent miss, but the next
                    // detector run after the floor-drop's real fix
                    // still passes).
                    candidates.clear();
                }
                syn::Stmt::Item(_) => {
                    // Nested items don't affect candidates in the
                    // enclosing block (they have their own scope).
                }
            }
        }
    }
}

impl<'ast> Visit<'ast> for FloorDropVisitor {
    fn visit_block(&mut self, block: &'ast syn::Block) {
        // Process this block's statement list for floor-drop patterns
        // BEFORE descending into nested blocks. Nested blocks (via
        // `visit::visit_block`) are then walked recursively.
        self.process_block(&block.stmts);
        syn::visit::visit_block(self, block);
    }
}

/// `_` or `_<name>` — the canonical floor-drop pattern's LHS.
fn is_ghost_pat(pat: &syn::Pat) -> bool {
    // Only `let _ = …` (Pat::Wild — the value is dropped IMMEDIATELY at the end
    // of the statement) is a floor-drop. A NAMED underscore-prefixed bind
    // `let _guard = …` (Pat::Ident starting with `_`) HOLDS the value to
    // end-of-scope — the canonical RAII idiom, e.g.
    // `let _owner_scope = SignalRuntime::push_subscription_owner(…)` — which is a
    // genuine production use, NOT a discard. Classifying it as a floor-drop was a
    // false negative (a wired surface reported unwired). The gaming vector the
    // ghost check defends against — `let _ = unwired_fn;` — is Pat::Wild and stays
    // caught; you cannot write a "reach that doesn't use the value" with a NAMED
    // binding because the binding keeps the value alive.
    matches!(pat, syn::Pat::Wild(_))
}

/// Extract the named identifier from a `Pat::Ident` whose name does
/// NOT start with `_` (a real binding, not a ghost).
fn extract_named_ident(pat: &syn::Pat) -> Option<String> {
    match pat {
        syn::Pat::Ident(pi) => {
            let name = pi.ident.to_string();
            if name.starts_with('_') {
                None
            } else {
                Some(name)
            }
        }
        _ => None,
    }
}

/// Extract the surface name from an `Expr::Call` or `Expr::MethodCall`.
///
/// Returns:
/// - `Some("MenuDef::new")` for `MenuDef::new(...)` (Call with
///   path expr).
/// - `Some("Foo::bar")` for `Foo::bar()` (Call with path).
/// - `Some("with_color")` for `expr.with_color(...)` (MethodCall).
/// - `None` for any other expression shape (literals, blocks,
///   if-expressions, etc.).
fn extract_call_surface(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Call(call) => {
            // The callee is the path: render the LAST TWO segments
            // (Type::method) for readability; for free functions, the
            // single segment is rendered.
            if let syn::Expr::Path(ep) = call.func.as_ref() {
                let segs: Vec<String> = ep
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                if segs.len() >= 2 {
                    return Some(format!(
                        "{}::{}",
                        segs[segs.len() - 2],
                        segs[segs.len() - 1]
                    ));
                } else if !segs.is_empty() {
                    return Some(segs[0].clone());
                }
            }
            None
        }
        syn::Expr::MethodCall(mc) => Some(mc.method.to_string()),
        _ => None,
    }
}

/// If `expr` is a bare path to a single identifier (e.g., `x` or
/// `crate::x` — but for our purpose only the simple case `x` matters
/// because floor-drops are intra-function bindings), return the
/// identifier name.
fn extract_simple_path_ident(expr: &syn::Expr) -> Option<String> {
    if let syn::Expr::Path(ep) = expr {
        if ep.path.segments.len() == 1 && ep.qself.is_none() {
            return Some(ep.path.segments[0].ident.to_string());
        }
    }
    None
}

/// Best-effort line-number extraction from a `syn::Local`.
///
/// `proc-macro2`'s `span-locations` feature is enabled in
/// `xtask/Cargo.toml` so `Span::start()` returns a real `LineColumn`
/// (1-based source line + column). Returns `None` for synthetic spans
/// the parser may emit on certain macro-expansion paths; the caller
/// falls back to `unwrap_or(0)`.
fn local_line_number(local: &syn::Local) -> Option<usize> {
    let line = local.let_token.span.start().line;
    if line == 0 {
        None
    } else {
        Some(line)
    }
}

/// Walk an expression tree for identifier uses; cancel any candidate
/// whose ident appears (except `exclude` — used when the candidate's
/// OWN RHS expression contains the ident, e.g., a builder pattern's
/// `foo` rebinding to its own builder chain).
fn scan_uses_and_cancel(
    expr: &syn::Expr,
    candidates: &mut std::collections::HashMap<String, (usize, String)>,
    exclude: &str,
) {
    let mut visitor = IdentUseVisitor::new();
    visitor.visit_expr(expr);
    for ident in visitor.idents {
        if ident == exclude {
            continue;
        }
        candidates.remove(&ident);
    }
}

/// Walks an expression and collects every identifier appearing in a
/// path-segment position. Conservative — emits both real uses and
/// type-name segments; the per-candidate map subtraction is the safety
/// net (only candidates whose ident shows up cancel).
struct IdentUseVisitor {
    idents: Vec<String>,
}

impl IdentUseVisitor {
    fn new() -> Self {
        Self { idents: Vec::new() }
    }
}

impl<'ast> Visit<'ast> for IdentUseVisitor {
    fn visit_ident(&mut self, ident: &'ast syn::Ident) {
        self.idents.push(ident.to_string());
    }
}

// ─────────────────────────────────────────────────────────────────────
// P4.14-fix2 Sub-deliverable E — Class 2 sub-variant detector
//   (crate-local-tests-as-production-caller for unconditional `pub fn`)
// ─────────────────────────────────────────────────────────────────────
//
// Folds task #555 (audit-ap11 reform — test-as-production-caller
// scope-discipline). Per CRITICAL.md § 3 Class 2 sub-variant:
//
// The STAFF_GUIDE.md §4 AP#11 doctrine permits crate-local-tests as
// production-reachable scope ONLY for surfaces gated with
// `#[cfg(any(test, feature = "__test-support"))]` (or equivalent). When
// an unconditional `pub fn` ships with NO production caller and ONLY
// crate-local tests + rustdoc `P4.<N>-fix1: wired to <test file>`
// markers as citations, the audit-ap11 reference-scan credits the
// test caller and reports the surface WIRED — satisfying the doctrine
// LETTER while violating its SPIRIT.
//
// The detector below scope-distinguishes:
//
// - For each NewSurface that's a `pub fn`, parse the defining file's
//   AST and check whether the function's attributes include a
//   `#[cfg(test)]` or `#[cfg(any(test, feature = "__test-support"))]`
//   gate (or compatible alternation order).
// - If the surface is unconditional `pub fn` (no cfg-gate) AND the
//   only callers are crate-local tests (per RefCounts) AND no
//   production caller exists in examples/ or framework_callers, emit
//   a `ClassTwoSubVariantFinding` with the canonical diagnostic
//   message naming the surface, callers, remediation, and audit-
//   doctrine reference.
// - The marker-citation detector additionally recognizes rustdoc
//   carrying the regex `P4\.\d+-fix\d+: wired to .* per audit-ap11
//   doctrine` shape and flags marker-only citations as the
//   Class 2 sub-variant defect.
//
// # Detector inputs
//
// - Workspace root path (for AST parsing of source files).
// - List of `NewSurface` entries (`pub fn` only — other surface
//   kinds are not addressed by Class 2 sub-variant; structs/traits/
//   enums have different reachability concerns).
// - Per-surface `RefCounts` already computed by the existing scan.
//
// # Detector output
//
// Vec of [`ClassTwoSubVariantFinding`] — one per surface flagged.

/// One Class 2 sub-variant finding produced by
/// `scan_workspace_for_class_2_sub_variants`.
#[derive(Debug, Clone)]
pub struct ClassTwoSubVariantFinding {
    /// The flagged surface — fully-qualified `crate::module::symbol`
    /// when known, else just the symbol name from `NewSurface::name`.
    pub surface: String,
    /// Workspace-relative path of the defining file.
    pub file: String,
    /// 1-based line number of the surface definition.
    pub line: u32,
    /// Caller scopes that ARE present (non-zero count) — for the
    /// diagnostic message. The Vec entries are human-readable strings
    /// like `"tests/crate-local"` or `"rustdoc marker (P4.14-fix1: wired)"`.
    pub callers: Vec<String>,
    /// Was the rustdoc `P4\.\d+-fix\d+: wired to ... per audit-ap11
    /// doctrine` marker observed in the file? When `true`, the
    /// diagnostic specifically calls out the marker as evidence the
    /// fix1 maker satisfied the doctrine LETTER while violating its
    /// SPIRIT.
    pub has_marker_citation: bool,
}

/// Format the Class 2 sub-variant diagnostic per the card § Sub-E
/// "detector's diagnostic message format" specification.
pub fn format_class_2_sub_variant_diagnostic(f: &ClassTwoSubVariantFinding) -> String {
    let callers_joined = if f.callers.is_empty() {
        String::from("(none — pure marker citation)")
    } else {
        f.callers.join(", ")
    };
    format!(
        "Class 2 sub-variant — crate-local-tests-as-production-caller for unconditional pub fn:\n  surface:  {}  ({}:{})\n  callers:  {}\n  remediation: gate with #[cfg(any(test, feature = \"__test-support\"))] OR add a non-test\n               production caller in examples/ or crates/<c>/src/\n  audit-doctrine ref: STAFF_GUIDE.md \u{00a7}4 P3.3.4b-fix2 + CRITICAL.md \u{00a7} 3 Class 2 sub-variant",
        f.surface, f.file, f.line, callers_joined
    )
}

/// Parse `source` to determine whether the `pub fn name` on the
/// definition line (1-based `def_line`) carries a __test-support cfg
/// gate. Returns `true` when the function has at least one attribute
/// equivalent to `#[cfg(test)]` or `#[cfg(any(test, feature =
/// "__test-support"))]` (alternation order irrelevant) on the function
/// itself OR on an enclosing impl-block / inline module.
///
/// Conservative fallback: when the file fails to parse OR the
/// matching `pub fn name` cannot be located unambiguously, returns
/// `false` (treat as unconditional). The detector is INTENDED to be
/// false-positive-direction conservative: marking ambiguous cases as
/// "unconditional" surfaces them for human review.
pub fn surface_is_test_support_gated(source: &str, fn_name: &str, def_line: usize) -> bool {
    surfaces_test_support_gated(source, &[(fn_name.to_string(), def_line)])
        .get(&(fn_name.to_string(), def_line))
        .copied()
        .unwrap_or(false)
}

/// Batched form of [`surface_is_test_support_gated`]: ONE `syn::parse_file`
/// and ONE visit answer the gating question for every `(fn_name, def_line)`
/// target in the file. The class-2 scan used to call the single-surface form
/// per surface, re-parsing `runtime.rs` (17k lines) once per surface it
/// declares — the audit's dominant cost (P4.20 follow-on, 2026-09-02).
pub fn surfaces_test_support_gated(
    source: &str,
    targets: &[(String, usize)],
) -> HashMap<(String, usize), bool> {
    match syn::parse_file(source) {
        Ok(file) => surfaces_test_support_gated_ast(&file, targets),
        Err(_) => targets.iter().map(|t| (t.clone(), false)).collect(),
    }
}

/// [`surfaces_test_support_gated`] on an already-parsed file.
pub fn surfaces_test_support_gated_ast(
    file: &syn::File,
    targets: &[(String, usize)],
) -> HashMap<(String, usize), bool> {
    let mut out: HashMap<(String, usize), bool> =
        targets.iter().map(|t| (t.clone(), false)).collect();
    let mut visitor = TestSupportGateVisitor {
        targets: targets.to_vec(),
        gated: HashMap::new(),
        ambient_test_gate_stack: Vec::new(),
    };
    visitor.visit_file(file);
    for (k, v) in visitor.gated {
        out.insert(k, v);
    }
    out
}

// A gate counts as test-only only when it is certainly OFF with test and
// __test-support OFF. Unknown production features stay unknown, never exempt.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ProductionCfg {
    On,
    Off,
    Unknown,
}
fn production_cfg(meta: &syn::Meta) -> ProductionCfg {
    use ProductionCfg::{Off, On, Unknown};
    match meta {
        syn::Meta::Path(path) if path.is_ident("test") => Off,
        syn::Meta::NameValue(value)
            if value.path.is_ident("feature")
                && matches!(&value.value, syn::Expr::Lit(l) if matches!(&l.lit,syn::Lit::Str(s) if s.value()=="__test-support")) =>
        {
            Off
        }
        syn::Meta::List(list) => {
            let Ok(args) = list.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return Unknown;
            };
            let states: Vec<_> = args.iter().map(production_cfg).collect();
            if list.path.is_ident("any") {
                if states.contains(&On) {
                    On
                } else if states.iter().all(|s| *s == Off) {
                    Off
                } else {
                    Unknown
                }
            } else if list.path.is_ident("all") {
                if states.contains(&Off) {
                    Off
                } else if states.iter().all(|s| *s == On) {
                    On
                } else {
                    Unknown
                }
            } else if list.path.is_ident("not") && states.len() == 1 {
                match states[0] {
                    On => Off,
                    Off => On,
                    Unknown => Unknown,
                }
            } else {
                Unknown
            }
        }
        _ => Unknown,
    }
}

/// AST visitor that checks whether the function `target_name` near
/// `target_line` has a __test-support cfg gate.
struct TestSupportGateVisitor {
    /// `(fn name, declared line)` pairs to classify in one pass.
    targets: Vec<(String, usize)>,
    gated: HashMap<(String, usize), bool>,
    ambient_test_gate_stack: Vec<bool>,
}

impl TestSupportGateVisitor {
    fn attrs_contain_test_support_gate(attrs: &[syn::Attribute]) -> bool {
        attrs.iter().any(|attr| {
            attr.path().is_ident("cfg")
                && attr
                    .parse_args::<syn::Meta>()
                    .is_ok_and(|meta| production_cfg(&meta) == ProductionCfg::Off)
        })
    }
}

impl<'ast> Visit<'ast> for TestSupportGateVisitor {
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let ambient = Self::attrs_contain_test_support_gate(&item.attrs);
        self.ambient_test_gate_stack.push(ambient);
        syn::visit::visit_item_impl(self, item);
        self.ambient_test_gate_stack.pop();
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        let ambient = Self::attrs_contain_test_support_gate(&item.attrs);
        self.ambient_test_gate_stack.push(ambient);
        syn::visit::visit_item_mod(self, item);
        self.ambient_test_gate_stack.pop();
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        // Match by name AND approximate line proximity (within ±6 of
        // the target line — the diff line may point at the start of
        // the function or several lines off due to attribute lines).
        let name = item.sig.ident.to_string();
        let span_line = item.sig.fn_token.span.start().line;
        for (target_name, target_line) in &self.targets {
            if name == *target_name && (span_line as isize - *target_line as isize).abs() <= 6 {
                let direct = Self::attrs_contain_test_support_gate(&item.attrs);
                let ambient = self.ambient_test_gate_stack.iter().any(|g| *g);
                self.gated
                    .insert((target_name.clone(), *target_line), direct || ambient);
            }
        }
        syn::visit::visit_impl_item_fn(self, item);
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        let name = item.sig.ident.to_string();
        let span_line = item.sig.fn_token.span.start().line;
        for (target_name, target_line) in &self.targets {
            if name == *target_name && (span_line as isize - *target_line as isize).abs() <= 6 {
                let direct = Self::attrs_contain_test_support_gate(&item.attrs);
                let ambient = self.ambient_test_gate_stack.iter().any(|g| *g);
                self.gated
                    .insert((target_name.clone(), *target_line), direct || ambient);
            }
        }
        syn::visit::visit_item_fn(self, item);
    }
}

/// Detect the `P4.<N>-fix<M>: wired to <test file> per audit-ap11
/// doctrine` rustdoc marker shape in the source string. Returns
/// `true` when at least one matching marker line is found.
///
/// The detector regex (simplified, no actual regex crate):
///   `P4\.\d+-fix\d+: wired to .* per audit-ap11 doctrine`
pub fn source_contains_marker_citation(source: &str, fn_name: &str) -> bool {
    // Localize the search to the function body's preceding rustdoc.
    // Cheap heuristic: search the entire file for `P4.<N>-fix<M>:
    // wired to ... per audit-ap11 doctrine` substrings; if at least
    // one such marker is present AND the function name appears in
    // the source as a `fn <name>` token, return true. The detector
    // is intentionally coarse — false-positive direction is "flag a
    // file containing a marker even if the marker pre-dates the
    // current function"; the closure (cfg-gate or remove the marker
    // text) is mechanical and reviewing is cheap.
    let has_fn = source.contains(&format!("fn {fn_name}"));
    if !has_fn {
        return false;
    }
    // The marker frequently spans multiple rustdoc lines:
    //
    //   /// P4.14-fix1: wired to
    //   /// `crates/openapp-widgets/tests/.../foo.rs::test_name` per
    //   /// audit-ap11 doctrine.
    //
    // Reconstruct continuous comment blocks (consecutive `//` /
    // `///` / `//!` lines) into a single joined string and search
    // the joined text for the canonical regex shape:
    //   `P4\.\d+-fix\d+:` ... `wired to` ... `per audit-ap11 doctrine`
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if !(trimmed.starts_with("//")) {
            i += 1;
            continue;
        }
        // Accumulate consecutive comment lines into one buffer.
        let mut joined = String::new();
        while i < lines.len() && lines[i].trim_start().starts_with("//") {
            let body = lines[i]
                .trim_start()
                .trim_start_matches('/')
                .trim_start_matches('!')
                .trim();
            joined.push_str(body);
            joined.push(' ');
            i += 1;
        }
        if joined_contains_marker(&joined) {
            return true;
        }
    }
    false
}

// ─────────────────────────────────────────────────────────────────────
// P4.15-fix1 Sub-F — Closure-installation-as-AP#11-witness detector
//   (closure body is no-op AND comment in vicinity self-incriminates
//    the closure as "the AP#11 reachability witness")
// ─────────────────────────────────────────────────────────────────────
//
// Mirrors the P4.14-fix2 Class 2 sub-variant detector pattern;
// INFORMATIONAL in v0.1 (does not fail the verdict). Per the
// 2026-05-19 forensic audit (`adac74a917b2b2064`), the
// closure-as-witness anti-pattern is:
//
//   .on_click({
//       // v0.1: no-op (the navigation routing lands in a v0.2 polish item).
//       // The on_click closure being installed is the AP#11 reachability witness.
//       |_idx, _seg: &String| { /* no-op */ }
//   })
//
// The closure compiles, the audit-ap11 reference-scan reports
// `Breadcrumb::on_click` as WIRED via the production caller, but the
// closure body is empty — clicking the chip does nothing. The
// LETTER (a reachable call site) is satisfied; the SPIRIT (real
// behavior at the call site) is not.
//
// # Detector contract
//
// A closure installation is *closure-as-witness* if:
//
//   1. The closure body is empty or trivially no-op (an empty block,
//      a block with only `let _ = ...` discards, OR a single
//      expression that's `{ }`).
//   2. AND the closure is installed via a builder method whose name
//      matches one of: `on_click | on_select | on_submit |
//      on_change | on_apply | on_dismiss | on_open | on_close |
//      on_drop | on_drag_start | on_drag_end`.
//   3. AND a comment in the immediate vicinity (3 lines above OR
//      inside the closure body OR 3 lines below) matches one of the
//      canonical self-incriminating regexes:
//        - `v0\.1:? no-op`
//        - `closure installation IS the AP#11`
//        - `AP#11 reachability witness`
//        - `the on_click closure being installed is the AP#11`
//
// # INFORMATIONAL v0.1
//
// The detector emits findings to STDOUT but does NOT fail the
// audit-ap11 verdict. Future promotion to FAIL (per a v0.2 escalation
// follow-on) requires the workspace baseline to be clean first; this
// card's `P4.15-fix1` closure eliminates all 3 closure-witness sites
// in Breadcrumb/Combobox/DisclosureGroup, but other examples may
// surface as the workspace grows. The v0.2 promotion path is tracked
// in `compaction_temp.md` §10 if any new findings surface during
// implementation.
//
// # Detector inputs
//
// - Source text of a file (string).
// - Output: `Vec<ClosureWitnessFinding>` — one per detected site.

/// One closure-installation-as-AP#11-witness finding.
#[derive(Debug, Clone)]
pub struct ClosureWitnessFinding {
    /// Workspace-relative path of the defining file (e.g.,
    /// `examples/file-explorer/src/lib.rs`).
    pub file: String,
    /// 1-based line number of the builder-method call (e.g., the
    /// `.on_click(` token).
    pub line: u32,
    /// The builder method name (`on_click`, `on_select`, etc.).
    pub builder: String,
    /// A short snippet of the self-incriminating comment phrase
    /// that matched the detector (best-effort, may be truncated).
    pub comment_snippet: String,
}

/// Format a closure-witness diagnostic per the canonical
/// AP#14-fix2 Class 2 sub-variant shape.
pub fn format_closure_witness_diagnostic(f: &ClosureWitnessFinding) -> String {
    format!(
        "Closure-installation-as-AP#11-witness — empty/no-op closure with self-incriminating comment:\n  surface:  {} closure at {}:{}\n  builder:  {}\n  comment:  {:?}\n  remediation: replace the no-op body with a real behavior, OR remove the\n               .{}() chain if the widget has no v0.1 click-handling contract\n  audit-doctrine ref: STAFF_GUIDE.md \u{00a7}4 + CRITICAL.md \u{00a7} P4.15-fix1 closure",
        f.builder, f.file, f.line, f.builder, f.comment_snippet, f.builder
    )
}

/// Per-source scan for closure-as-witness pattern matches. Returns
/// one `ClosureWitnessFinding` per detected site (file-agnostic; the
/// `file` field is the caller-supplied workspace-relative path).
///
/// The detector is line-based + regex-light: it scans for `.<builder>(`
/// tokens and inspects the surrounding 3-line window for the
/// self-incriminating comment phrases. Closure-body emptiness is
/// approximated by looking for a body that's `|...| { /* no-op */ }`
/// or `|...| {}` or a block with ONLY a comment + `}`.
///
/// This is a structural scan (no `syn` AST traversal) to keep the
/// detector cheap + comprehensible. The false-positive direction is
/// "flag a closure with a real body that happens to have a v0.1
/// no-op comment nearby" — accepted per v0.1 INFORMATIONAL discipline.
pub fn scan_source_for_closure_witness_pattern(
    file_path: &str,
    source: &str,
) -> Vec<ClosureWitnessFinding> {
    let mut findings = Vec::new();
    let builders = [
        "on_click",
        "on_select",
        "on_submit",
        "on_change",
        "on_apply",
        "on_dismiss",
        "on_open",
        "on_close",
        "on_drop",
        "on_drag_start",
        "on_drag_end",
    ];
    let witness_phrases = [
        "v0.1: no-op",
        "v0.1 no-op",
        "closure installation IS the AP#11",
        "closure installation is the AP#11",
        "AP#11 reachability witness",
        "the on_click closure being installed is the AP#11",
        "the on_select closure being installed is the AP#11",
        "the on_submit closure being installed is the AP#11",
    ];
    let lines: Vec<&str> = source.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        for builder in builders.iter() {
            let needle = format!(".{builder}(");
            let Some(_pos) = line.find(&needle) else {
                continue;
            };
            // Look for the self-incriminating comment phrase in
            // [i-2, i+8] window (3 lines above + closure body within
            // ~8 lines below). Heuristic — the closure body is usually
            // a small block.
            let lo = i.saturating_sub(2);
            let hi = (i + 8).min(lines.len());
            let mut comment_snippet: Option<String> = None;
            for line in &lines[lo..hi] {
                let trimmed = line.trim_start();
                if !trimmed.starts_with("//") {
                    continue;
                }
                for phrase in witness_phrases.iter() {
                    if trimmed.contains(phrase) {
                        // Capture a short snippet for the diagnostic
                        // (the line, trimmed).
                        let snippet = trimmed.trim_end().to_string();
                        let snippet = if snippet.len() > 100 {
                            format!("{}…", &snippet[..100])
                        } else {
                            snippet
                        };
                        comment_snippet = Some(snippet);
                        break;
                    }
                }
                if comment_snippet.is_some() {
                    break;
                }
            }
            let Some(snippet) = comment_snippet else {
                continue;
            };
            // Approximate body-emptiness check: scan the lines
            // following the `.on_*(` for either `{ /* no-op */ }`,
            // `|...| {}`, or a body that's just comment-only. This is
            // a heuristic — false-positive direction (flagging a
            // closure with a real body but a stale comment) is the
            // v0.1 INFORMATIONAL stance.
            let body_window: String = lines[i..hi].join(" ");
            // Strip whitespace + check if the closure body has any
            // non-comment, non-empty-block content. Look for the
            // first `|` (closure arg start) then the matching `}`.
            // Cheap shape: see if the body window contains `{ }` or
            // `{ /* ... */ }` with no other non-comment code.
            // For simplicity, we accept the comment witness alone as
            // sufficient — the SPEC says the comment IS the smoking
            // gun. If a future false-positive surfaces, the v0.2
            // detector can tighten body-emptiness checks.
            let _ = body_window; // reserved for future tightening
            findings.push(ClosureWitnessFinding {
                file: file_path.to_string(),
                line: (i as u32) + 1,
                builder: builder.to_string(),
                comment_snippet: snippet,
            });
            // Avoid double-counting if a line has multiple builder
            // tokens (unlikely but possible).
            break;
        }
    }
    findings
}

/// Workspace-wide aggregator for the closure-witness detector. Walks
/// `crates/*/src/`, `examples/*/src/`, and reads each `.rs` file's
/// content. Emits one `ClosureWitnessFinding` per detected site
/// across the entire workspace.
///
/// INFORMATIONAL v0.1 — the workspace-level audit-ap11 verdict does
/// NOT fail when this returns non-empty findings.
pub fn scan_workspace_for_closure_witness_pattern(repo_root: &Path) -> Vec<ClosureWitnessFinding> {
    let mut out = Vec::new();
    for relative in list_files(
        repo_root,
        &[
            ":(glob)crates/*/src/**/*.rs",
            ":(glob)examples/*/src/**/*.rs",
        ],
    ) {
        let source =
            crate::walk::read_source(&repo_root.join(&relative)).expect("AP11 readable source");
        out.extend(scan_source_for_closure_witness_pattern(
            &relative,
            source.original(),
        ));
    }
    out
}

// ─────────────────────────────────────────────────────────────────────
// P4-theme-fix4 Sub-D — Theme-blind widget detector
//   (widget paints text via `painter.draw_paragraph(...)` /
//    `painter.draw_text(...)` without reading `ctx.theme.*` AND
//    without an explicit `// AP#11-DEFERRED: theme-blind-by-design`
//    rustdoc marker)
// ─────────────────────────────────────────────────────────────────────
//
// Mirrors the P4.14-fix2 Class 2 sub-variant detector pattern;
// **ENFORCING as of Phase 4.3 TC.3b** — a non-empty theme-blind
// finding set FAILS the audit-ap11 verdict (folded into
// [`audit_verdict_passes`]). Pre-TC.3b the scan was INFORMATIONAL
// (reported but excluded from the gate). Per the 2026-05-25 audit
// (`audit-widget-theme-consumption-survey.md`),
// the theme-blind-widget anti-pattern is:
//
//   impl Renderable for SomeWidget {
//       fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
//           // Paints text with a hardcoded color literal — never
//           // reads `ctx.theme.color` / `ctx.theme.surface` / etc.
//           ctx.painter.draw_paragraph(&para, ...);
//       }
//   }
//
// Pre-`p4-theme-fix3` the workspace tolerated theme-blind widgets
// because `WidgetApp::new()` defaulted to NOT following the system
// theme (so the hardcoded colors looked OK in light mode by accident).
// Post-fix3 default-flip the same pattern fails WCAG-AA in dark mode
// because the runtime now installs `Theme::system_signal()` by
// default but the widget's paint body ignores it.
//
// # Detector contract
//
// A widget paint body is *theme-blind* if:
//
//   1. The body of a `fn paint(&self, ctx: &mut PaintCtx<'_>, ...)`
//      method contains a `painter.draw_paragraph(...)` or
//      `painter.draw_text(...)` invocation.
//   2. AND the SAME paint body's source text opens none of
//      `PaintCtx`'s theme doors: the cascaded `ctx.theme` (a field
//      read or `&ctx.theme` handed to a helper) or the resolved
//      `ctx.app_theme()` / `ctx.app_theme` (card `w3-03`).
//   3. AND no `// AP#11-DEFERRED: theme-blind-by-design` marker
//      appears in the 30 lines immediately preceding the `fn paint`
//      signature (the marker grants an explicit opt-out for widgets
//      that paint semantic-color content like syntax-highlighted
//      keywords).
//
// # ENFORCING (Phase 4.3 TC.3b)
//
// The detector emits findings to STDOUT AND fails the audit-ap11
// verdict when the finding set is non-empty (folded into
// [`audit_verdict_passes`] alongside `unwired_n` / `floor_drop_n` /
// `canonical_fail`). This is the workspace-wide enforcement half of
// the D9 paint-body contract (Entry 2 §D2.5; INDEX D9 co-gate with
// TC.3a's per-widget pixel witnesses). Pre-TC.3b the scan was
// INFORMATIONAL — promotion required the workspace baseline to be
// clean of theme-blind findings first, which TC.3b's workspace pass
// delivered in the same atomic commit (AC-3/AC-6). A body resolves a
// finding by reading `ctx.theme.*` (the common path) OR carrying an
// explicit `// AP#11-DEFERRED: theme-blind-by-design <reason>` marker.
//
// # Detector inputs
//
// - Source text of a file (string).
// - Output: `Vec<ThemeBlindFinding>` — one per detected site.

/// One theme-blind widget finding.
#[derive(Debug, Clone)]
pub struct ThemeBlindFinding {
    /// Workspace-relative path of the defining file (e.g.,
    /// `crates/openapp-widgets/src/avatar.rs`).
    pub file: String,
    /// 1-based line number of the `fn paint(` signature.
    pub line: u32,
    /// The widget type-name as extracted from the enclosing
    /// `impl Renderable for <Widget>` block. Best-effort; may be
    /// `<unknown>` if the impl header is not adjacent.
    pub surface: String,
    /// Count of `painter.draw_paragraph(...)` /
    /// `painter.draw_text(...)` invocations in the paint body.
    pub paint_text_calls: usize,
    /// Count of `ctx.theme.*` references in the paint body
    /// (always 0 for a flagged finding; the field is included
    /// for diagnostic clarity).
    pub theme_reads: usize,
}

/// Format a theme-blind diagnostic per the canonical AP#14-fix2
/// Class 2 sub-variant shape.
pub fn format_theme_blind_diagnostic(f: &ThemeBlindFinding) -> String {
    format!(
        "Theme-blind widget — paints text without reading ctx.theme.*:\n  surface:  {}  ({}:{})\n  paint-text-calls: {}\n  ctx.theme.* reads: {}\n  remediation: read ctx.theme.* or a role off ctx.app_theme() in paint, OR\n               add `// AP#11-DEFERRED: theme-blind-by-design <reason>` marker\n               above the fn paint() signature\n  audit-doctrine ref: STAFF_GUIDE.md \u{00a7}4 + CRITICAL.md \u{00a7} P4-theme-fix4 closure",
        f.surface, f.file, f.line, f.paint_text_calls, f.theme_reads
    )
}

/// Per-source scan for the theme-blind widget pattern. Returns one
/// `ThemeBlindFinding` per detected `fn paint(...)` body that draws
/// text without reading `ctx.theme.*` AND lacks the explicit
/// theme-blind-by-design marker.
///
/// The detector is line-based + brace-counted: it finds the start of
/// each `fn paint(...)` body, extracts the body via brace matching,
/// then scans the body for the three signal phrases. The enclosing
/// impl header is extracted by walking back up the source text to the
/// nearest `impl Renderable for ...` line (or `impl FindBarOverlay
/// for ...` / other Renderable-adjacent paint surfaces).
///
/// False-positive direction: paint bodies that use a sibling-passed
/// theme (e.g., a top-level helper takes `theme: &ComputedStyle`
/// instead of `ctx: &PaintCtx`) may evade detection. Conversely a body
/// that genuinely reads the cascade by passing `ctx.theme` (the whole
/// `&ComputedStyle`) to a helper such as `is_dark_cascade(ctx.theme)`
/// — without a literal `ctx.theme.<field>` access — is flagged even
/// though it IS theme-aware; the TC.3b workspace pass resolves such a
/// body by documenting the `ctx.theme.background`-gated swap it already
/// performs (mirroring the non-flagged `TextField::paint` sibling),
/// NOT by silencing it with a marker (AC-4). Under the TC.3b ENFORCING
/// promotion the detector is load-bearing on the verdict — see
/// `audit_verdict_passes`.
pub fn scan_source_for_theme_blind_widgets(
    file_path: &str,
    source: &str,
) -> Vec<ThemeBlindFinding> {
    let mut findings = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        // Trigger: a line that contains `fn paint(` AND a `PaintCtx`
        // argument shape (one of `PaintCtx<` / `PaintCtx` / `&mut
        // PaintCtx<`). Excludes unrelated `fn paint_*` helpers (e.g.,
        // `fn paint_scrollbar` is a private helper, not the
        // `Renderable::paint` entry point — but we scan it too since
        // it carries the same theme-blind risk if it draws text;
        // false-positive direction accepted per v0.1).
        if !(line.contains("fn paint(") || line.contains("fn paint<")) {
            i += 1;
            continue;
        }
        if !line.contains("PaintCtx") {
            i += 1;
            continue;
        }
        // Find the opening brace of the body — may be on the same
        // line or the next one.
        let mut body_start_line = i;
        let mut found_brace = false;
        // The loop index `k` is captured into `body_start_line`, so a bare
        // `for line in &lines[..]` would lose the position we need (clippy
        // 1.96 needless_range_loop misfires when the index itself is the
        // value being recorded).
        #[allow(clippy::needless_range_loop)]
        for k in i..(i + 4).min(lines.len()) {
            if lines[k].contains('{') {
                body_start_line = k;
                found_brace = true;
                break;
            }
        }
        if !found_brace {
            i += 1;
            continue;
        }
        // Walk the body via brace counting from body_start_line.
        // First-brace open count = 1 (the `{` at the end of the
        // signature line). Continue until depth returns to 0.
        let mut depth: i32 = 0;
        let mut body_end_line = body_start_line;
        let mut counted_open_on_first = false;
        // `k` is recorded into `body_end_line` (the position where the
        // brace depth returns to zero), so the index is load-bearing here
        // (clippy 1.96 needless_range_loop).
        #[allow(clippy::needless_range_loop)]
        for k in body_start_line..lines.len() {
            for ch in lines[k].chars() {
                if ch == '{' {
                    depth += 1;
                    counted_open_on_first = true;
                } else if ch == '}' {
                    depth -= 1;
                }
            }
            if counted_open_on_first && depth <= 0 {
                body_end_line = k;
                break;
            }
        }
        if body_end_line <= body_start_line {
            i += 1;
            continue;
        }
        // Extract body text (inclusive of the signature line so we
        // can search for `ctx.theme.` references anywhere in the
        // function scope).
        let body: String = lines[i..=body_end_line].join("\n");
        // Signal 1: paint-text calls.
        let paint_text_calls = count_paint_text_calls(&body);
        if paint_text_calls == 0 {
            i = body_end_line + 1;
            continue;
        }
        // Signal 2: `ctx.theme.` reads.
        let theme_reads = body.matches("ctx.theme.").count()
            + body.matches("theme.color").count()
            + body.matches("theme.surface").count()
            + body.matches("theme.background").count()
            // The whole cascade handed to a helper by reference — the blessed
            // ARCH §8.4.1 idiom, e.g. `cascade_with_accessibility(&ctx.theme, …)`
            // / `resolve_chrome_paint(&ctx.theme)` / `is_dark_cascade(&ctx.theme)`.
            // The paint body has no literal `ctx.theme.<field>` (the field read is
            // inside the helper), so the scan above misses it and mislabels a
            // correctly-themed widget as theme-blind. A hardcoded-color widget
            // references `ctx.theme` in NO form, so this credits only bodies that
            // genuinely feed the cascade into their color computation.
            + body.matches("&ctx.theme").count()
            // The resolved-`Theme` door (card `w3-03`): `PaintCtx::app_theme()`
            // and its (private) backing field. A body whose inks and
            // fills are ROLE reads (`ctx.app_theme().on_background`,
            // `defaults::neutral_fill(ctx.app_theme())`) reads the theme as
            // surely as one reading `ctx.theme.color`; one substring covers
            // the accessor, the field and a borrow of either.
            + body.matches("ctx.app_theme").count();
        if theme_reads > 0 {
            i = body_end_line + 1;
            continue;
        }
        // Signal 3: explicit `// AP#11-DEFERRED: theme-blind-by-design`
        // marker in the 30 lines preceding `fn paint`. Mirrors the
        // P4.14-fix2 deferred-marker check.
        let lo = i.saturating_sub(30);
        let preamble: String = lines[lo..i].join("\n");
        let has_marker = preamble.contains("theme-blind-by-design")
            || preamble.contains("AP#11-DEFERRED: theme-blind");
        if has_marker {
            i = body_end_line + 1;
            continue;
        }
        // Extract the enclosing widget type-name by walking back to
        // the nearest `impl Renderable for ` line within ~80 lines.
        let scan_lo = i.saturating_sub(80);
        let mut surface = String::from("<unknown>");
        for k in (scan_lo..i).rev() {
            let t = lines[k].trim_start();
            if let Some(rest) = t.strip_prefix("impl Renderable for ") {
                // Take everything up to the next `{` / whitespace /
                // generic-arg `<`.
                let name_end = rest
                    .find(|c: char| c == '{' || c == '<' || c.is_whitespace())
                    .unwrap_or(rest.len());
                surface = rest[..name_end].trim().to_string();
                break;
            }
            // Also pick up `impl FindBarOverlay for ...` / sibling
            // paint-impl shapes.
            if let Some(rest) = t.strip_prefix("impl FindBarOverlay for ") {
                let name_end = rest
                    .find(|c: char| c == '{' || c == '<' || c.is_whitespace())
                    .unwrap_or(rest.len());
                surface = rest[..name_end].trim().to_string();
                break;
            }
        }
        findings.push(ThemeBlindFinding {
            file: file_path.to_string(),
            line: (i as u32) + 1,
            surface,
            paint_text_calls,
            theme_reads,
        });
        i = body_end_line + 1;
    }
    findings
}

/// Count the number of paint-text-flavored invocations in a function
/// body. Both `painter.draw_paragraph(...)` /
/// `painter.draw_text(...)` invocations count, as does the
/// `ctx.painter.draw_paragraph(...)` / `ctx.painter.draw_text(...)`
/// variant.
fn count_paint_text_calls(body: &str) -> usize {
    let mut n = 0;
    n += body.matches(".draw_paragraph(").count();
    n += body.matches(".draw_text(").count();
    n += body.matches(".fill_text(").count();
    n
}

/// Compute the `audit-ap11` PASS/FAIL verdict from the four enforcing
/// finding counts. Returns `true` for PASS (exit 0), `false` for FAIL
/// (exit 1).
///
/// # Enforcing inputs (each fails the verdict when non-zero)
///
/// - `unwired_n` — new public surfaces with zero production callers and
///   no `// AP#11-DEFERRED` marker (the original AP#11 ship-gate).
/// - `canonical_fail` — canonical-5 enumeration regressions.
/// - `floor_drop_n` — public-API construction floor-drops (P4.8-fix2).
/// - `theme_blind_n` — paint() bodies drawing text without reading
///   `ctx.theme.*` and without a `theme-blind-by-design` marker. **Folded
///   into the verdict under Phase 4.3 TC.3b** (promoted from INFORMATIONAL
///   to ENFORCING; the D9 paint-body contract is now a workspace-wide
///   enforced invariant). Before TC.3b this count was reported but
///   excluded from the gate.
///
/// # AP#18 revert-replay anchor
///
/// `theme_blind_n` participating in this `&&`-chain is the one
/// load-bearing line the TC.3b AP#18 arm reverts: drop the `theme_blind_n
/// == 0` conjunct and a non-empty theme-blind finding set no longer fails
/// the verdict, flipping the self-test enforcing arm RED. See
/// `xtask/tests/misc/seam_audit_ap11_self_test.rs`
/// `theme_blind_finding_drives_fail_verdict`.
pub fn audit_verdict_passes(
    unwired_n: usize,
    canonical_fail: u32,
    floor_drop_n: usize,
    theme_blind_n: usize,
) -> bool {
    unwired_n == 0 && canonical_fail == 0 && floor_drop_n == 0 && theme_blind_n == 0
}

/// Workspace-wide aggregator for the theme-blind widget detector.
/// Walks `crates/*/src/` and emits one `ThemeBlindFinding` per
/// detected site. **ENFORCING as of Phase 4.3 TC.3b** — a non-empty
/// return now fails the `audit-ap11` verdict (see `audit_verdict_passes`).
pub fn scan_workspace_for_theme_blind_widgets(repo_root: &Path) -> Vec<ThemeBlindFinding> {
    let mut out = Vec::new();
    for relative in list_files(repo_root, &[":(glob)crates/*/src/**/*.rs"]) {
        let source =
            crate::walk::read_source(&repo_root.join(&relative)).expect("AP11 readable source");
        out.extend(scan_source_for_theme_blind_widgets(
            &relative,
            source.original(),
        ));
    }
    out
}

/// Per-block test for the marker regex shape
/// `P4\.\d+-fix\d+:` ... `wired to` ... `per audit-ap11 doctrine`.
fn joined_contains_marker(joined: &str) -> bool {
    // Find `P4.<digits>-fix<digits>:` token start.
    let mut start = 0;
    while let Some(idx) = joined[start..].find("P4.") {
        let abs = start + idx;
        let after_p4 = &joined[abs + 3..];
        let digit_end = after_p4
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after_p4.len());
        if digit_end == 0 {
            start = abs + 3;
            continue;
        }
        let after_n = &after_p4[digit_end..];
        let Some(rest) = after_n.strip_prefix("-fix") else {
            start = abs + 3 + digit_end;
            continue;
        };
        let fix_digit_end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if fix_digit_end == 0 {
            start = abs + 3 + digit_end + 4;
            continue;
        }
        let after_fix = &rest[fix_digit_end..];
        let Some(after_colon) = after_fix.strip_prefix(":") else {
            start = abs + 3 + digit_end + 4 + fix_digit_end;
            continue;
        };
        // Search the remainder for the two phrase markers.
        if after_colon.contains("wired to") && after_colon.contains("per audit-ap11 doctrine") {
            return true;
        }
        start = abs + 3 + digit_end + 4 + fix_digit_end + 1;
    }
    false
}

/// Aggregate Class 2 sub-variant detection across the supplied list
/// of new surfaces. For each `pub fn` surface that has only crate-
/// local-test callers AND no __test-support cfg gate AND no production
/// caller (in `examples` or `framework_callers`), emit a finding.
/// Also emits a finding when a marker-citation rustdoc shape is
/// observed on an unconditional `pub fn` regardless of the caller
/// scopes (the marker IS the smoking gun).
pub fn scan_workspace_for_class_2_sub_variants(
    repo_root: &Path,
    surfaces: &[(NewSurface, RefCounts)],
) -> Vec<ClassTwoSubVariantFinding> {
    scan_workspace_for_class_2_sub_variants_with(repo_root, &ParsedFiles::new(repo_root), surfaces)
}

/// [`scan_workspace_for_class_2_sub_variants`] over a shared parse cache.
pub fn scan_workspace_for_class_2_sub_variants_with(
    repo_root: &Path,
    cache: &ParsedFiles,
    surfaces: &[(NewSurface, RefCounts)],
) -> Vec<ClassTwoSubVariantFinding> {
    let _ = repo_root;
    let mut out = Vec::new();
    // One read + one parse per defining file: gate every fn surface of a
    // file in a single visit instead of re-parsing the file per surface
    // (runtime.rs alone declares hundreds of surfaces).
    let mut sources: HashMap<&str, std::rc::Rc<ParsedFile>> = HashMap::new();
    let mut targets_by_file: HashMap<&str, Vec<(String, usize)>> = HashMap::new();
    for (s, _) in surfaces {
        if s.kind == SurfaceKind::Fn {
            targets_by_file
                .entry(s.file.as_str())
                .or_default()
                .push((s.name.clone(), s.line as usize));
        }
    }
    let mut gating: HashMap<&str, HashMap<(String, usize), bool>> = HashMap::new();
    for (file, targets) in &targets_by_file {
        let Some(parsed) = cache.get(file) else {
            continue;
        };
        let gated = match parsed.ast.as_ref() {
            Some(ast) => surfaces_test_support_gated_ast(ast, targets),
            None => targets.iter().map(|t| (t.clone(), false)).collect(),
        };
        gating.insert(file, gated);
        sources.insert(file, parsed);
    }
    for (s, c) in surfaces {
        // Only `pub fn` surfaces are addressed by Class 2 sub-variant.
        if s.kind != SurfaceKind::Fn {
            continue;
        }
        let Some(parsed) = sources.get(s.file.as_str()) else {
            continue;
        };
        let source: &str = &parsed.source;
        let gated = gating
            .get(s.file.as_str())
            .and_then(|m| m.get(&(s.name.clone(), s.line as usize)))
            .copied()
            .unwrap_or(false);
        if gated {
            continue; // cfg-gated `pub fn` is the canonical accepted pattern
        }
        let has_marker = source_contains_marker_citation(source, &s.name);
        // Production-caller scopes: examples + framework_callers.
        // Class 2 sub-variant triggers when these are zero AND
        // either crate-local tests OR a marker citation is the only
        // citation.
        let has_production_caller = c.examples > 0 || c.framework_callers > 0;
        if has_production_caller {
            continue;
        }
        let has_crate_local_test = c.tests_crate_local > 0;
        let has_v23_or_phase = c.tests_v23 > 0 || c.tests_phase > 0;
        // The V-23 + phase tests are workspace-root tests — those
        // are STILL test callers, but the CRITICAL.md § 3 Class 2
        // canonical case is specifically `tests/v23_*` AS production
        // caller (see CommandPalette). For the SUB-variant we focus
        // on crate-local + marker-only; if v23/phase is the only
        // citation, that's the Class 2 main variant (already filed
        // as task #555 and partially closed by other cards). We
        // include the sub-variant flagging logic here for any
        // unconditional `pub fn` whose only callers are tests OR
        // marker citations.
        if has_crate_local_test || has_marker || has_v23_or_phase {
            let mut callers = Vec::new();
            if has_crate_local_test {
                callers.push(format!(
                    "crates/<c>/tests/ ({} ref(s))",
                    c.tests_crate_local
                ));
            }
            if has_v23_or_phase {
                callers.push(format!(
                    "tests/v23_*/phase*.rs ({} ref(s))",
                    c.tests_v23 + c.tests_phase
                ));
            }
            if has_marker {
                callers.push(String::from("rustdoc P4.<N>-fix<M> marker citation"));
            }
            out.push(ClassTwoSubVariantFinding {
                surface: s.name.clone(),
                file: s.file.clone(),
                line: s.line,
                callers,
                has_marker_citation: has_marker,
            });
        }
    }
    out
}

/// Env-var short-circuit reverting `count_refs` to its pre-P4.20
/// fixed-string `git grep -F` substring scan. Exists solely for the
/// AP#15 RED-test revert-replay protocol (see
/// `xtask/tests/misc/audit_witnesses.rs::ap11_audit_rejects_let_underscore_ghost_reach`).
/// Production runs MUST NOT set it.
pub const TOKEN_GREP_REVERT_ENV: &str = "OPENAPP_AUDIT_AP11_REVERT_TO_TOKEN_GREP";

/// One newly-introduced public surface discovered in the diff.
#[derive(Debug, Clone)]
pub struct NewSurface {
    /// File path relative to the workspace root (e.g.,
    /// `crates/openapp-paint/src/skia/painter.rs`).
    pub file: String,
    /// Line number in the FILE (HEAD-side), 1-based. Best-effort —
    /// derived from the `git diff` hunk header so it points at the
    /// hunk start, not the exact line within the hunk.
    pub line: u32,
    /// The kind of surface (`fn`, `struct`, `trait`, `enum`).
    pub kind: SurfaceKind,
    /// The identifier name (e.g., `with_cache_config`).
    pub name: String,
    /// The full raw line as it appears in the diff (for human report).
    pub raw_line: String,
    /// If `Some`, the surface carried a preceding `// AP#11-DEFERRED:
    /// <reason>` marker in the diff and is exempted from the unwired
    /// verdict. The captured reason text is the user-visible
    /// disposition. P3.3.4b feature.
    pub deferred_reason: Option<String>,
}

/// What kind of public item was introduced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    /// `pub fn` or `pub(crate) fn` / `pub(super) fn`.
    Fn,
    /// `pub struct`.
    Struct,
    /// `pub trait`.
    Trait,
    /// `pub enum`.
    Enum,
}

impl SurfaceKind {
    /// Short label for the audit report.
    pub fn label(self) -> &'static str {
        match self {
            Self::Fn => "fn",
            Self::Struct => "struct",
            Self::Trait => "trait",
            Self::Enum => "enum",
        }
    }
}

/// Reference counts for one surface across the production-reachable scopes.
///
/// Five scopes total (P3.3.4b-fix2 extended from four; P3.3.4a
/// foundation shipped with only `examples` + `tests_phase`):
///
/// 1. `examples` — `examples/*/src/**/*.rs`
/// 2. `tests_phase` — `tests/phase*.rs`
/// 3. `tests_v23` — `tests/v23_*.rs` (V-23 user-binary smoke harness
///    consumers)
/// 4. `framework_callers` — `crates/openapp-*/src/**/*.rs`, INCLUDING
///    the surface's own defining file. The fixed-string grep counts
///    every line containing the token; the definition line `pub fn
///    <name>(...)` contributes 1 to the count, so the "wired" threshold
///    in this scope is **≥2** (definition itself + ≥1 caller). The
///    `count_refs` post-grep accounting subtracts the definition self-
///    reference before exposing the count, so `framework_callers == 0`
///    after subtraction means "no caller anywhere in the framework"
///    (NOT "no definition"). **Fix A under P3.3.4b-fix2: pre-fix2 this
///    field was `framework_other_files` and excluded the defining
///    file entirely, which hid valid same-file callers like
///    `name_event_loop_init_failure` consumed by `run_app` in the SAME
///    `app.rs`.**
/// 5. `tests_crate_local` — `crates/openapp-*/tests/**/*.rs` +
///    `crates/openapp/tests/**/*.rs` (crate-local integration tests). cfg-gated diagnostic helpers like
///    `require_event_loop_construction_succeeded` and
///    `require_monitor_swap_succeeded` are consumed from these files
///    (e.g., `crates/openapp-platform/tests/seam_d2_l7_*.rs`). **Fix B
///    under P3.3.4b-fix2: pre-fix2 the audit did NOT scan this glob,
///    which produced false-positive UNWIRED verdicts on every
///    cfg-gated helper whose only valid consumer lives crate-locally.**
#[derive(Debug, Clone, Copy)]
pub struct RefCounts {
    /// Match count in `examples/*/src/**/*.rs`.
    pub examples: u32,
    /// Match count in `tests/phase*.rs` (workspace-root cross-crate
    /// ship-gates).
    pub tests_phase: u32,
    /// Match count in `tests/v23_*.rs` (V-23 user-binary smoke harness
    /// consumers; added under P3.3.4b).
    pub tests_v23: u32,
    /// Match count in `crates/openapp-*/src/**/*.rs` across the WHOLE
    /// framework, with the surface's single definition-site self-
    /// reference subtracted off (so the value equals the number of
    /// non-definition callers; ≥1 means "at least one production
    /// caller in framework code anywhere"). **Renamed from
    /// `framework_other_files` under P3.3.4b-fix2 Fix A** — pre-fix2
    /// this field excluded the defining file entirely, hiding valid
    /// same-file callers.
    pub framework_callers: u32,
    /// Match count in `crates/openapp-*/tests/**/*.rs` +
    /// `crates/openapp/tests/**/*.rs` (crate-local integration tests;
    /// **added under P3.3.4b-fix2 Fix B**; the umbrella's own tests joined
    /// in heat 1 lane D — the `openapp-*` glob skipped the one shipped
    /// crate, the same pair `framework_callers` already names).
    pub tests_crate_local: u32,
}

impl RefCounts {
    /// Total references across all five scopes.
    pub fn total(self) -> u32 {
        self.examples
            + self.tests_phase
            + self.tests_v23
            + self.framework_callers
            + self.tests_crate_local
    }
}

// Test-helper callers belong to test reachability, never production reachability.
fn with_test_helper_refs(mut counts: RefCounts, test_only: bool, helper_refs: u32) -> RefCounts {
    if test_only {
        counts.tests_crate_local = counts.tests_crate_local.saturating_add(helper_refs);
    }
    counts
}

/// Reference counts for the canonical-5 self-test. The canonical
/// surfaces are framework-internal primitives whose AP#11 production
/// callers live in `crates/openapp-*/src/` widget bodies (e.g.,
/// `TextField::dispatch_event` calls `ctx.request_focus`). The audit
/// of NEW surfaces uses the narrower `examples/` + `tests/phase*.rs`
/// scope per the AP#11 card spec; the self-test uses the broader
/// production scope so a canonical-5 reference that lives only inside
/// a widget body still counts.
#[derive(Debug, Clone, Copy)]
pub struct CanonicalRefCounts {
    /// Match count in `examples/*/src/**/*.rs`.
    pub examples: u32,
    /// Match count in `tests/phase*.rs`.
    pub tests_phase: u32,
    /// Match count in `crates/openapp-*/src/**/*.rs` EXCLUDING the file
    /// the symbol is defined in (best-effort: see `count_production_refs`).
    pub production_callers: u32,
}

impl CanonicalRefCounts {
    /// Total across all three scopes.
    pub fn total(self) -> u32 {
        self.examples + self.tests_phase + self.production_callers
    }
}

/// One canonical-5 entry the self-test verifies.
#[derive(Debug, Clone, Copy)]
struct CanonicalEntry {
    label: &'static str,
    /// The fixed-string token to grep for. Choose the smallest unique
    /// substring (e.g., method name) to maximize recall.
    grep_token: &'static str,
}

/// The v0.1 canonical AP#11 5/5 enumeration. See STAFF_GUIDE §11.
const CANONICAL_5: &[CanonicalEntry] = &[
    CanonicalEntry {
        label: "PaintCache::with_cache_config",
        grep_token: "with_cache_config",
    },
    CanonicalEntry {
        label: "EventCtx::request_focus",
        grep_token: "request_focus",
    },
    CanonicalEntry {
        label: "FocusManager::focus_next",
        grep_token: "focus_next",
    },
    CanonicalEntry {
        label: "FocusManager::focus_prev",
        grep_token: "focus_prev",
    },
    CanonicalEntry {
        label: "Widget::register_text_model",
        grep_token: "register_text_model",
    },
    CanonicalEntry {
        label: "FindBarOverlay (paint / hit_test_click)",
        grep_token: "FindBarOverlay",
    },
];

/// Run the full audit and write the report to stdout. Returns the
/// process exit code: 0 PASS, 1 FAIL (unwired surfaces or canonical
/// regression), 2 tool error.
///
/// Accepts CLI args after the subcommand. Supported:
/// - `--baseline <tag-or-ref>` — explicit baseline override (otherwise
///   the latest `phase-N-shipped` tag is auto-detected).
pub fn run() -> i32 {
    run_with_args(&std::env::args().skip(2).collect::<Vec<_>>())
}

/// Inner entry point that takes a pre-parsed arg vec — used by tests
/// and by the binary entry point. Args do NOT include `argv[0]` or the
/// subcommand name; only the trailing options.
pub fn run_with_args(args: &[String]) -> i32 {
    let repo_root = match find_repo_root() {
        Some(p) => p,
        None => {
            eprintln!(
                "[audit-ap11] error: could not locate workspace root (no Cargo.toml ancestor)"
            );
            return 2;
        }
    };
    println!("[audit-ap11] workspace root: {}", repo_root.display());
    let timing = std::env::var("OPENAPP_AP11_TIMING")
        .map(|v| v == "1")
        .unwrap_or(false);
    let t0 = std::time::Instant::now();
    let lap = |label: &str| {
        if timing {
            eprintln!(
                "[audit-ap11][timing] {label}: {:.1}s",
                t0.elapsed().as_secs_f64()
            );
        }
    };

    let mut baseline_override: Option<String> = None;
    let mut all_surfaces_mode = false;
    let mut use_cache = std::env::var("OPENAPP_AP11_NO_CACHE")
        .map(|v| v != "1")
        .unwrap_or(true);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--baseline" => {
                baseline_override = it.next().cloned();
                if baseline_override.is_none() {
                    eprintln!("[audit-ap11] error: --baseline requires an argument");
                    return 2;
                }
            }
            "--all" => all_surfaces_mode = true,
            "--no-cache" => use_cache = false,
            other => {
                eprintln!("[audit-ap11] error: unknown argument: {other}");
                eprintln!("usage: cargo xtask audit-ap11 [--baseline <ref>] [--all] [--no-cache]");
                return 2;
            }
        }
    }
    let baseline = if all_surfaces_mode {
        Ok(String::from("<all>"))
    } else {
        match baseline_override {
            Some(b) => Ok(b),
            None => latest_shipped_tag(&repo_root),
        }
    };
    // Verdict replay: the audit is a pure function of the tree, so an
    // unchanged tree (HEAD tree id + every dirty/untracked file's bytes)
    // replays the stored verdict instead of re-parsing the workspace.
    let cache_key = if use_cache {
        audit_cache_key(&repo_root, &format!("{baseline:?}|{all_surfaces_mode}"))
    } else {
        None
    };
    if let Some(key) = &cache_key {
        if let Some((code, summary)) = audit_cache_read(key) {
            println!(
                "[audit-ap11] tree unchanged since the last run (key {key}) — replaying verdict:"
            );
            print!("{summary}");
            return code;
        }
    }
    let cache = ParsedFiles::new(&repo_root);
    let baseline = match baseline {
        Ok(t) => t,
        Err(e) => {
            eprintln!("[audit-ap11] error: {e}");
            return 2;
        }
    };
    let baseline_sha = git_rev_parse(&repo_root, &baseline).unwrap_or_else(|_| "<unknown>".into());
    println!(
        "[audit-ap11] baseline tag: {baseline} (commit {})",
        baseline_sha.chars().take(7).collect::<String>()
    );

    println!("[audit-ap11] scanning new public surfaces since baseline...");
    lap("baseline+tag resolved");
    let surfaces = match if all_surfaces_mode {
        Ok(collect_all_surfaces(&repo_root, &cache))
    } else {
        collect_new_surfaces(&repo_root, &baseline)
    } {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[audit-ap11] error: {e}");
            return 2;
        }
    };
    println!(
        "[audit-ap11] {} new public surface(s) found in crates/openapp-*/src/",
        surfaces.len()
    );

    println!(
        "[audit-ap11] reference scan: examples/ + tests/phase*.rs + tests/v23_*.rs + crates/openapp-*/src/ + crates/openapp/src/ (incl. defining file, def-site subtracted) + crates/openapp-*/tests/ + crates/openapp/tests/ (P3.3.4b-fix2 scope)"
    );

    // Build the per-scope production-caller index ONCE (default AST
    // path only). This hoists `syn::parse_file` out of the per-surface
    // loop: each scope's files are parsed a single time, then every one
    // of the ~934 surface lookups is answered by five `HashMap` gets.
    //
    // This is what keeps the audit from panicking. The old loop called
    // `count_refs` -> `ast_count` per surface, re-parsing every scoped
    // file for each surface (O(surfaces × files) parses); proc-macro2's
    // process-global `SourceMap` accumulates a `u32` byte offset per
    // parse and overflowed past ~934 surfaces. Parsing each file once
    // caps the SourceMap at ~total-source-size (a few MB) — no overflow
    // — and is behaviour-identical (see `ScopeIndices`).
    //
    // When the operator opts into the pre-P4.20 token-grep revert
    // (AP#15 replay protocol), the AST index is irrelevant: fall back to
    // per-surface `count_refs`, which routes to `count_refs_token_grep`
    // (git-grep subprocesses, no parsing, no overflow).
    let revert_to_token_grep = std::env::var(TOKEN_GREP_REVERT_ENV)
        .map(|v| v == "1")
        .unwrap_or(false);
    let scope_indices = if revert_to_token_grep {
        None
    } else {
        Some(ScopeIndices::build_with(&repo_root, &cache))
    };

    lap("scope indices built (or skipped)");
    let mut targets_by_file: HashMap<&str, Vec<(String, usize)>> = HashMap::new();
    for surface in &surfaces {
        if surface.kind == SurfaceKind::Fn {
            targets_by_file
                .entry(&surface.file)
                .or_default()
                .push((surface.name.clone(), surface.line as usize));
        }
    }
    let mut test_only_gates = HashMap::new();
    for (file, targets) in targets_by_file {
        if let Some(parsed) = cache.get(file) {
            if let Some(ast) = parsed.ast.as_ref() {
                test_only_gates.insert(file, surfaces_test_support_gated_ast(ast, &targets));
            }
        }
    }
    let mut unwired: Vec<(NewSurface, RefCounts)> = Vec::new();
    let mut wired: Vec<(NewSurface, RefCounts)> = Vec::new();
    let mut deferred: Vec<(NewSurface, RefCounts)> = Vec::new();
    for s in &surfaces {
        let counts = match &scope_indices {
            Some(idx) => {
                let gated = test_only_gates
                    .get(s.file.as_str())
                    .and_then(|g| g.get(&(s.name.clone(), s.line as usize)))
                    .copied()
                    .unwrap_or(false);
                with_test_helper_refs(
                    idx.ref_counts(&s.name),
                    gated,
                    idx.test_helper_callers.get(&s.name).copied().unwrap_or(0),
                )
            }
            None => count_refs(&repo_root, &s.name, Some(&s.file)),
        };
        if s.deferred_reason.is_some() {
            deferred.push((s.clone(), counts));
        } else if counts.total() == 0 {
            unwired.push((s.clone(), counts));
        } else {
            wired.push((s.clone(), counts));
        }
    }

    if !unwired.is_empty() {
        println!();
        println!("UNWIRED (production caller missing — AP#11 candidate):");
        for (s, c) in &unwired {
            println!(
                "  - {}:{}  pub {} {}",
                s.file,
                s.line,
                s.kind.label(),
                s.name
            );
            println!("    raw: {}", s.raw_line.trim());
            println!(
                "    refs: examples={} tests/phase*={} tests/v23_*={} framework-callers={} tests/crate-local={}",
                c.examples,
                c.tests_phase,
                c.tests_v23,
                c.framework_callers,
                c.tests_crate_local,
            );
        }
    }

    if !deferred.is_empty() {
        println!();
        println!("DEFERRED (// AP#11-DEFERRED marker — exempted from verdict):");
        for (s, c) in &deferred {
            println!(
                "  - {}:{}  pub {} {}  (examples={}, tests/phase*={}, tests/v23_*={}, framework-callers={}, tests/crate-local={})",
                s.file,
                s.line,
                s.kind.label(),
                s.name,
                c.examples,
                c.tests_phase,
                c.tests_v23,
                c.framework_callers,
                c.tests_crate_local,
            );
            println!(
                "    reason: {}",
                s.deferred_reason.as_deref().unwrap_or("(none)")
            );
        }
    }

    if !wired.is_empty() {
        println!();
        println!("WIRED:");
        for (s, c) in &wired {
            println!(
                "  - {}:{}  pub {} {}  (examples={}, tests/phase*={}, tests/v23_*={}, framework-callers={}, tests/crate-local={})",
                s.file,
                s.line,
                s.kind.label(),
                s.name,
                c.examples,
                c.tests_phase,
                c.tests_v23,
                c.framework_callers,
                c.tests_crate_local,
            );
        }
    }

    // Self-test: canonical 5/5 enumeration must remain wired.
    // Broader scope than the new-surface audit: the canonical primitives
    // (PaintCache / request_focus / focus_next / caret install / FindBar
    // overlay) have production callers inside widget bodies in
    // `crates/openapp-*/src/`, not directly in example bodies. The
    // self-test asserts the WIRED state by counting production callers
    // in addition to example + ship-gate references.
    println!();
    lap("main loop done");
    println!("[audit-ap11] self-test — canonical AP#11 enumeration:");
    let mut canonical_fail = 0u32;
    let mut canonical_ok = 0u32;
    for entry in CANONICAL_5 {
        let c = count_canonical_refs(&repo_root, entry.grep_token, scope_indices.as_ref());
        let ok = c.total() >= 1;
        let status = if ok { "OK " } else { "FAIL" };
        println!(
            "  [{status}] {:<45} examples={} tests/phase*={} prod={}",
            entry.label, c.examples, c.tests_phase, c.production_callers
        );
        if ok {
            canonical_ok += 1;
        } else {
            canonical_fail += 1;
        }
    }

    // P4.8-fix2 — floor-drop detector pass. Walks every file matching
    // the scope globs and looks for the canonical
    // `let <ident> = <pub-fn-call>; ... let _ = <ident>;` pattern. The
    // canonical case is the v0.1 P4.8 counter floor-drop deleted by
    // P4.8-fix1; post-fix2 the workspace should report ZERO findings.
    // Any non-zero count → an UNWIRED-FLOOR-DROP defect needs
    // resolution per the STAFF_GUIDE §4 AP#11 doctrine extension
    // (either real wiring or an `// AP#11-DEFERRED: ...` marker
    // immediately preceding the floor-dropped construction).
    println!();
    lap("canonical self-test done");
    println!("[audit-ap11] floor-drop scan: examples/ + crates/openapp-*/src/ + crates/openapp/src/ (P4.8-fix2)");
    let floor_drops = scan_workspace_for_floor_drops_with(&repo_root, &cache);
    if !floor_drops.is_empty() {
        println!();
        println!("UNWIRED-FLOOR-DROP (public-API construction floor-dropped — AP#11 defect):");
        for f in &floor_drops {
            println!(
                "  - {}:{}  pub-API surface `{}` bound to `{}` then floor-dropped at line {}",
                f.file, f.construction_line, f.surface, f.ident, f.discard_line
            );
        }
    }

    // P4.14-fix2 Sub-deliverable E — Class 2 sub-variant detector
    // (folds task #555). Walk every `pub fn` NewSurface in the diff
    // baseline + check whether the defining file's AST carries a
    // `#[cfg(test)]` / `#[cfg(any(test, feature = "__test-support"))]`
    // gate. Unconditional `pub fn` whose only callers are crate-local
    // tests (or carry a `P4.<N>-fix<M>: wired to ... per audit-ap11
    // doctrine` rustdoc marker citation) is the Class 2 sub-variant
    // defect identified by forensic audit `afd565b69806dea3b`.
    //
    // The scan is INFORMATIONAL — it does NOT fail the verdict in
    // v0.1 (the existing UNWIRED/floor-drop verdicts are the
    // ship-gate). Future amendments may promote Class 2 sub-variant
    // findings to FAIL once the workspace baseline is cleaned.
    println!();
    println!(
        "[audit-ap11] Class 2 sub-variant scan: unconditional pub fn with crate-local-tests-as-production-caller (P4.14-fix2 Sub-E; folds task #555)"
    );
    let all_surfaces: Vec<(NewSurface, RefCounts)> = wired
        .iter()
        .cloned()
        .chain(unwired.iter().cloned())
        .chain(deferred.iter().cloned())
        .collect();
    lap("floor-drop scan done");
    let class_2_findings =
        scan_workspace_for_class_2_sub_variants_with(&repo_root, &cache, &all_surfaces);
    if !class_2_findings.is_empty() {
        println!();
        println!("CLASS-2-SUB-VARIANT (unconditional pub fn whose only callers are crate-local tests or marker citations):");
        for f in &class_2_findings {
            println!("{}", format_class_2_sub_variant_diagnostic(f));
        }
    }

    // P4.15-fix1 Sub-F — Closure-installation-as-AP#11-witness detector
    // (NEW). Walks the workspace src/ files looking for the canonical
    // self-incriminating closure-witness anti-pattern:
    //
    //   .on_click({
    //       // v0.1: no-op (...). The on_click closure being installed
    //       // is the AP#11 reachability witness — the verifier reads
    //       // this call site.
    //       |_idx, _seg| { /* no-op */ }
    //   })
    //
    // INFORMATIONAL in v0.1 (does NOT fail the verdict). Mirrors the
    // Class 2 sub-variant scan above. Future v0.2 promotion-to-FAIL
    // requires the workspace baseline to be empty first.
    println!();
    println!(
        "[audit-ap11] closure-witness scan: empty/no-op on_* closures with self-incriminating comment (P4.15-fix1 Sub-F)"
    );
    lap("class-2 scan done");
    let closure_witness_findings = scan_workspace_for_closure_witness_pattern(&repo_root);
    if !closure_witness_findings.is_empty() {
        println!();
        println!("CLOSURE-AS-WITNESS (empty/no-op closures with self-incriminating comments — INFORMATIONAL):");
        for f in &closure_witness_findings {
            println!("{}", format_closure_witness_diagnostic(f));
        }
    }

    // P4-theme-fix4 Sub-D — Theme-blind widget detector.
    // Walks the workspace `crates/*/src/` and emits one finding per
    // `fn paint(...)` body that draws text via
    // `painter.draw_paragraph(...)` / `painter.draw_text(...)`
    // without reading `ctx.theme.*` AND lacks the explicit
    // `// AP#11-DEFERRED: theme-blind-by-design` rustdoc marker.
    //
    // **ENFORCING as of Phase 4.3 TC.3b** — a non-empty finding set
    // FAILS the verdict (folded into `audit_verdict_passes` below).
    // This is the workspace-wide enforcement half of the D9 paint-body
    // contract (co-gated with TC.3a's per-widget pixel witnesses). The
    // workspace baseline was cleaned of theme-blind findings in the
    // same atomic TC.3b commit (AC-3/AC-6). Pre-TC.3b: INFORMATIONAL.
    println!();
    println!(
        "[audit-ap11] theme-blind-widget scan: paint() bodies drawing text without reading ctx.theme.* (P4-theme-fix4 Sub-D; ENFORCING since TC.3b)"
    );
    lap("closure-witness scan done");
    let theme_blind_findings = scan_workspace_for_theme_blind_widgets(&repo_root);
    lap("theme-blind scan done");
    if !theme_blind_findings.is_empty() {
        println!();
        println!("THEME-BLIND-WIDGET (paint() bodies drawing text without ctx.theme.* reads — ENFORCING, fails verdict):");
        for f in &theme_blind_findings {
            println!("{}", format_theme_blind_diagnostic(f));
        }
    }

    let unwired_n = unwired.len();
    let deferred_n = deferred.len();
    let wired_n = wired.len();
    let floor_drop_n = floor_drops.len();
    let class_2_n = class_2_findings.len();
    let closure_witness_n = closure_witness_findings.len();
    let theme_blind_n = theme_blind_findings.len();
    println!();
    let mut summary = String::new();
    for (s, _) in &unwired {
        summary.push_str(&format!(
            "  - {}:{}  pub {} {}\n",
            s.file,
            s.line,
            s.kind.label(),
            s.name
        ));
    }
    let code = if audit_verdict_passes(unwired_n, canonical_fail, floor_drop_n, theme_blind_n) {
        0
    } else {
        1
    };
    if code == 0 {
        println!(
            "[audit-ap11] verdict: PASS (0 unwired new surfaces; {wired_n} wired; {deferred_n} deferred via marker; 0 floor-drops; {class_2_n} class-2-sub-variant info; {closure_witness_n} closure-witness info; 0 theme-blind-widget findings; canonical {canonical_ok}/{}: all wired)",
            CANONICAL_5.len()
        );
        summary_push_verdict(&mut summary, "PASS", unwired_n, wired_n, deferred_n);
    } else {
        println!(
            "[audit-ap11] verdict: FAIL ({unwired_n} unwired new surface(s); {wired_n} wired; {deferred_n} deferred via marker; {floor_drop_n} floor-drop(s); {class_2_n} class-2-sub-variant info; {closure_witness_n} closure-witness info; {theme_blind_n} theme-blind-widget finding(s) [ENFORCING — TC.3b]; canonical {canonical_ok}/{} wired, {canonical_fail} regressed)",
            CANONICAL_5.len()
        );
        summary_push_verdict(&mut summary, "FAIL", unwired_n, wired_n, deferred_n);
    }
    if let Some(key) = &cache_key {
        audit_cache_write(key, code, &summary);
    }
    code
}

/// Walk parents of CWD until we find a Cargo.toml that lists `[workspace]`.
fn find_repo_root() -> Option<PathBuf> {
    Some(crate::walk::resolve_workspace_root())
}

/// Find the most-recently-created `phase-*-shipped` tag. We sort tags
/// by creator date (matches how the project's tags are produced — one
/// per phase ship).
fn latest_shipped_tag(repo_root: &Path) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("tag")
        .arg("--sort=-creatordate")
        .output()
        .map_err(|e| format!("git tag invocation failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git tag exited non-zero: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        let t = line.trim();
        if t.starts_with("phase-") && t.ends_with("-shipped") {
            return Ok(t.to_string());
        }
    }
    Err("no `phase-*-shipped` tag found in repository".to_string())
}

/// Resolve a ref to a short SHA.
fn git_rev_parse(repo_root: &Path, refname: &str) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("rev-parse")
        .arg(refname)
        .output()
        .map_err(|e| format!("git rev-parse failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git rev-parse exited non-zero: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Parse the unified-diff output of `git diff <baseline> --
/// crates/openapp-*/src/**/*.rs` for added lines that introduce a new
/// `pub fn` / `pub struct` / `pub trait` / `pub enum`.
///
/// **P3.3.4b change:** the diff is taken against the WORKING TREE
/// (not `HEAD`), so a maker preparing an AP#7 atomic commit sees the
/// audit verdict over their uncommitted changes BEFORE committing.
/// In CI the working tree is identical to HEAD (post-checkout), so
/// the result matches what `baseline...HEAD` would have produced. The
/// shift removes the chicken-and-egg of "commit to see the verdict,
/// then amend the commit if the verdict surprises" — useful for the
/// `// AP#11-DEFERRED` marker workflow where the maker is adding the
/// marker AND the pub fn in the same atomic edit.
///
/// Only the `+++ b/...` filename header + the `@@ ...` hunk header
/// drive `file` + `line`; added lines (`+...`) are scanned for the
/// public-surface regex.
pub fn collect_new_surfaces(repo_root: &Path, baseline: &str) -> Result<Vec<NewSurface>, String> {
    // Pathspec uses git's `:(glob)` magic prefix because the default
    // pathspec syntax does NOT expand `**` (only single-segment `*`).
    // See `git help glossary` → "pathspec — glob magic".
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("diff")
        .arg(baseline)
        .arg("--unified=0")
        .arg("--no-color")
        .arg("--")
        .arg(":(glob)crates/openapp-*/src/**/*.rs")
        .output()
        .map_err(|e| format!("git diff failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git diff exited non-zero: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let diff = String::from_utf8_lossy(&out.stdout);
    Ok(parse_diff_for_new_surfaces(&diff)
        .into_iter()
        .filter(|surface| !is_dev_only_helper_crate(&surface.file))
        .collect())
}

/// Pure parser — extracted so it can be unit-tested without invoking git.
///
/// P3.3.4b extension: detects `// AP#11-DEFERRED: <reason>` markers on
/// the diff line IMMEDIATELY preceding a `pub` line within the same
/// hunk. The marker comment text is captured into
/// `NewSurface::deferred_reason`. Whitespace before the `//` is
/// allowed. The match is strict — a marker line followed by a blank
/// line or by another comment line does NOT carry over to a later
/// `pub` line; the marker must be immediately above its `pub`.
/// Every `pub` surface in `crates/openapp-*/src/**/*.rs` (the `--all` mode):
/// the whole tree instead of "added since the baseline tag", with the same
/// per-item `// AP#11-DEFERRED: <reason>` marker rule as the diff parser.
pub fn collect_all_surfaces(repo_root: &Path, cache: &ParsedFiles) -> Vec<NewSurface> {
    let mut out = Vec::new();
    for rel in list_files(repo_root, &[":(glob)crates/openapp-*/src/**/*.rs"]) {
        let Some(parsed) = cache.get(&rel) else {
            continue;
        };
        let mut pending_deferred: Option<String> = None;
        for (idx, content) in parsed.source.lines().enumerate() {
            let trimmed = content.trim_start();
            if trimmed.starts_with("//") {
                pending_deferred = extract_ap11_deferred_marker(trimmed);
                continue;
            }
            if let Some((kind, name)) = extract_pub_surface(trimmed) {
                out.push(NewSurface {
                    file: rel.clone(),
                    line: (idx + 1) as u32,
                    kind,
                    name,
                    raw_line: content.to_string(),
                    deferred_reason: pending_deferred.take(),
                });
            } else {
                pending_deferred = None;
            }
        }
    }
    out
}

/// Surfaces ADDED by a `git diff --unified=0` (the baseline-tag mode): every
/// `+` line that declares a `pub` item, with the `// AP#11-DEFERRED: <reason>`
/// marker on the immediately preceding added comment line.
pub fn parse_diff_for_new_surfaces(diff: &str) -> Vec<NewSurface> {
    let mut out = Vec::new();
    let mut cur_file: Option<String> = None;
    let mut cur_line: u32 = 0;
    let mut in_hunk = false;
    // Pending deferred marker reason, captured from the previous added
    // line. Cleared if the next added line is NOT a `pub`-led surface.
    let mut pending_deferred: Option<String> = None;

    for raw in diff.lines() {
        // File header: `+++ b/<path>` — the post-image filename.
        if let Some(rest) = raw.strip_prefix("+++ b/") {
            cur_file = Some(rest.to_string());
            in_hunk = false;
            pending_deferred = None;
            continue;
        }
        // Also skip the `--- a/...` header.
        if raw.starts_with("--- ") {
            continue;
        }
        // Hunk header: `@@ -A,B +C,D @@ ...`. We need C (the post-image
        // start line). Format is `+C` or `+C,D`. Hunks reset the
        // pending-deferred state — a marker doesn't carry across
        // discontiguous diff regions.
        if let Some(rest) = raw.strip_prefix("@@ ") {
            // Find the `+...` segment.
            for piece in rest.split_whitespace() {
                if let Some(p) = piece.strip_prefix('+') {
                    let n = p.split(',').next().unwrap_or("");
                    if let Ok(v) = n.parse::<u32>() {
                        cur_line = v;
                    }
                    break;
                }
            }
            in_hunk = true;
            pending_deferred = None;
            continue;
        }
        if !in_hunk {
            continue;
        }
        // Added line — starts with `+` but NOT `+++` (caught above).
        let Some(content) = raw.strip_prefix('+') else {
            // Context/removed lines don't advance our post-image line
            // counter under --unified=0 (no context emitted). They
            // also break the deferred-marker carry-over.
            pending_deferred = None;
            continue;
        };
        let Some(file) = cur_file.as_deref() else {
            continue;
        };
        // Skip rustdoc / line comment lines — `pub fn ...` inside a doc
        // comment is not a real surface introduction. BUT: an
        // `// AP#11-DEFERRED: <reason>` marker on a comment line
        // captures into `pending_deferred` for the NEXT added line.
        let trimmed = content.trim_start();
        if trimmed.starts_with("//") {
            if let Some(reason) = extract_ap11_deferred_marker(trimmed) {
                pending_deferred = Some(reason);
            } else {
                // Any other comment line resets the pending marker —
                // the marker must be IMMEDIATELY above its `pub`.
                pending_deferred = None;
            }
            cur_line = cur_line.wrapping_add(1);
            continue;
        }
        if let Some((kind, name)) = extract_pub_surface(trimmed) {
            out.push(NewSurface {
                file: file.to_string(),
                line: cur_line,
                kind,
                name,
                raw_line: content.to_string(),
                deferred_reason: pending_deferred.take(),
            });
        } else {
            // Non-pub, non-comment added line → clear pending marker.
            pending_deferred = None;
        }
        cur_line = cur_line.wrapping_add(1);
    }

    out
}

/// Recognize `// AP#11-DEFERRED: <reason>` markers. Returns the reason
/// text trimmed of leading/trailing whitespace. The marker MUST start
/// with `//` and the keyword is matched case-sensitively. Allowed
/// shapes:
///
/// - `// AP#11-DEFERRED: <reason>` (canonical)
/// - `//AP#11-DEFERRED: <reason>` (no space after `//`)
/// - `/// AP#11-DEFERRED: <reason>` (doc comment — also accepted so
///   the marker can live inside rustdoc when convenient)
///
/// Returns `None` for any line that does not contain the keyword.
pub fn extract_ap11_deferred_marker(comment_line: &str) -> Option<String> {
    // Normalize leading slashes; accept `//`, `///`, `//!`, etc.
    let body = comment_line.trim_start_matches('/').trim_start();
    let rest = body.strip_prefix("AP#11-DEFERRED")?;
    let rest = rest.trim_start();
    // Optional `:` separator.
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    let reason = rest.trim();
    if reason.is_empty() {
        // Marker without a reason is still a valid signal but we
        // record a synthetic placeholder so the report shows something.
        Some("(no reason provided)".to_string())
    } else {
        Some(reason.to_string())
    }
}

/// Recognize `pub fn NAME`, `pub(crate) fn NAME`, `pub struct NAME`,
/// `pub trait NAME`, `pub enum NAME`, and return the kind + identifier.
///
/// Skips test-only items (impl-block `pub fn` inside `#[cfg(test)]`
/// modules CANNOT be detected by this line-local recognizer — that's a
/// documented limitation; P3.3.4b may add an AST-aware filter).
pub fn extract_pub_surface(line: &str) -> Option<(SurfaceKind, String)> {
    // Strip optional `pub(crate)` / `pub(super)` / `pub(in ...)` visibility
    // refinement. Bare `pub` also matches.
    let mut rest = line.strip_prefix("pub")?;
    // Skip optional `(...)` after `pub`.
    if let Some(after_paren) = rest.strip_prefix('(') {
        // Find the matching ')'. We don't validate nesting — visibility
        // refinements in Rust never nest parens.
        let close = after_paren.find(')')?;
        rest = &after_paren[close + 1..];
    }
    rest = rest.trim_start();
    let (kind, after_keyword) = if let Some(r) = rest.strip_prefix("fn ") {
        (SurfaceKind::Fn, r)
    } else if let Some(r) = rest.strip_prefix("async fn ") {
        (SurfaceKind::Fn, r)
    } else if let Some(r) = rest.strip_prefix("unsafe fn ") {
        (SurfaceKind::Fn, r)
    } else if let Some(r) = rest.strip_prefix("struct ") {
        (SurfaceKind::Struct, r)
    } else if let Some(r) = rest.strip_prefix("trait ") {
        (SurfaceKind::Trait, r)
    } else if let Some(r) = rest.strip_prefix("enum ") {
        (SurfaceKind::Enum, r)
    } else if let Some(r) = rest.strip_prefix("unsafe trait ") {
        (SurfaceKind::Trait, r)
    } else {
        return None;
    };
    // The identifier runs up to the first non-ident character. Rust
    // identifiers are `[A-Za-z_][A-Za-z0-9_]*`. We accept any character
    // outside that class as the terminator (covers `<`, `(`, `{`, ` `,
    // `:`, `;`, `=`).
    let end = after_keyword
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(after_keyword.len());
    let name = after_keyword[..end].trim();
    if name.is_empty() || !name.chars().next().map(is_ident_start).unwrap_or(false) {
        return None;
    }
    Some((kind, name.to_string()))
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

/// Count `git grep -F`-style fixed-string references to `token` across
/// the five production-reachable scopes per the P3.3.4b-fix2 scope
/// extension:
///
/// - `examples/*/src/**/*.rs` — user-shipped example binaries
/// - `tests/phase*.rs` — workspace-root cross-crate phase ship-gates
/// - `tests/v23_*.rs` — V-23 user-binary smoke harness consumers
/// - `crates/openapp-*/src/**/*.rs` INCLUDING `defining_file`, with the
///   single definition-site self-reference subtracted off so the
///   reported value is the count of NON-definition callers anywhere in
///   the framework. **Fix A under P3.3.4b-fix2** — pre-fix2 the scope
///   excluded `defining_file` entirely, hiding valid same-file callers
///   (e.g., `name_event_loop_init_failure` consumed by `run_app` in
///   the SAME `app.rs`).
/// - `crates/openapp-*/tests/**/*.rs` + `crates/openapp/tests/**/*.rs` —
///   crate-local integration tests. **Fix B under P3.3.4b-fix2** — pre-fix2 the audit did not scan
///   this glob, producing false-positive UNWIRED verdicts on
///   cfg-gated diagnostic helpers (e.g.,
///   `require_event_loop_construction_succeeded` consumed only from
///   `crates/openapp-platform/tests/seam_d2_l7_*.rs`).
///
/// `defining_file` is the file path the surface was extracted from
/// (workspace-relative, matches the form `git grep` emits). The
/// framework scope counts ALL files matching the glob and then
/// SUBTRACTS 1 if `defining_file` matched (the definition-line self-
/// reference). Pass `None` to skip the subtraction (used by some tests
/// where the caller already controls the fixture).
///
/// Pathspecs use git's `:(glob)` magic prefix so recursive `**`
/// resolves correctly (the default pathspec syntax matches `*` only
/// within a single path segment).
pub fn count_refs(repo_root: &Path, token: &str, defining_file: Option<&str>) -> RefCounts {
    // P4.20 #AUDIT-2 revert short-circuit: when the operator opts in
    // (AP#15 RED-test replay protocol), fall back to the pre-P4.20
    // fixed-string `git grep -F` scan. Production runs MUST NOT set
    // this env var; the AST walker is the load-bearing classifier.
    if std::env::var(TOKEN_GREP_REVERT_ENV)
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        return count_refs_token_grep(repo_root, token, defining_file);
    }
    count_refs_ast(repo_root, token, defining_file)
}

/// AST-walker classifier (post-P4.20 #AUDIT-2 fix).
///
/// For each scoped source file, parse with `syn::parse_file` and visit
/// every expression node with `GhostReachVisitor`. Reaches to `token`
/// occurring inside a `let _` / `let _<name>` binding RHS are
/// classified as syntactic-only and do NOT contribute to the wired
/// count; reaches in any other position count as production callers.
fn count_refs_ast(repo_root: &Path, token: &str, defining_file: Option<&str>) -> RefCounts {
    count_refs_ast_with(
        repo_root,
        &ParsedFiles::new(repo_root),
        token,
        defining_file,
    )
}

/// `count_refs_ast` over a shared parse cache: N tokens cost one parse of
/// each scope instead of N (the index-equivalence unit test exercises this
/// legacy path for a handful of tokens).
pub fn count_refs_ast_with(
    repo_root: &Path,
    cache: &ParsedFiles,
    token: &str,
    defining_file: Option<&str>,
) -> RefCounts {
    let examples = ast_count(
        repo_root,
        cache,
        token,
        &[
            ":(glob)examples/*/src/**/*.rs",
            ":(glob)crates/openapp-*/examples/**/*.rs",
        ],
        None,
    );
    let tests_phase = ast_count(
        repo_root,
        cache,
        token,
        &[":(glob)tests/**/phase*.rs"],
        None,
    );
    let tests_v23 = ast_count(repo_root, cache, token, &[":(glob)tests/**/v23_*.rs"], None);
    let framework_callers = ast_count(
        repo_root,
        cache,
        token,
        &[
            ":(glob)crates/openapp-*/src/**/*.rs",
            ":(glob)crates/openapp/src/**/*.rs",
        ],
        defining_file,
    );
    let tests_crate_local = ast_count(
        repo_root,
        cache,
        token,
        &[
            ":(glob)crates/openapp-*/tests/**/*.rs",
            ":(glob)crates/openapp/tests/**/*.rs",
        ],
        None,
    );
    RefCounts {
        examples,
        tests_phase,
        tests_v23,
        framework_callers,
        tests_crate_local,
    }
}

/// Pre-P4.20 token-grep classifier — preserved for the AP#15 revert-
/// replay protocol. Identical behaviour to the original `count_refs`
/// body; ghost-token `let _ = ...` reaches inflate the count.
fn count_refs_token_grep(repo_root: &Path, token: &str, defining_file: Option<&str>) -> RefCounts {
    let examples = grep_count(
        repo_root,
        token,
        &[
            ":(glob)examples/*/src/**/*.rs",
            ":(glob)crates/openapp-*/examples/**/*.rs",
        ],
    );
    let tests_phase = grep_count(repo_root, token, &[":(glob)tests/**/phase*.rs"]);
    let tests_v23 = grep_count(repo_root, token, &[":(glob)tests/**/v23_*.rs"]);
    let framework_callers = grep_count_with_self_subtract(
        repo_root,
        token,
        &[
            ":(glob)crates/openapp-*/src/**/*.rs",
            ":(glob)crates/openapp/src/**/*.rs",
        ],
        defining_file,
    );
    let tests_crate_local = grep_count(
        repo_root,
        token,
        &[
            ":(glob)crates/openapp-*/tests/**/*.rs",
            ":(glob)crates/openapp/tests/**/*.rs",
        ],
    );
    RefCounts {
        examples,
        tests_phase,
        tests_v23,
        framework_callers,
        tests_crate_local,
    }
}

/// Run an AST-classified count over the files matching `paths` in the
/// git index of `repo_root`. Uses `git ls-files` to enumerate the files
/// honoring the pathspec; reads each file directly from disk (the
/// pathspec uses `:(glob)` magic prefix for `**` recursion). For each
/// file, parses with `syn::parse_file` and visits with a
/// `GhostReachVisitor` targeted at `token`.
///
/// If `defining_file` is `Some(df)` and `df` contributes to the count,
/// ONE production-caller match is subtracted from `df`'s contribution
/// to strip the definition-line self-reference. This mirrors the
/// `grep_count_with_self_subtract` semantics from the pre-P4.20 audit.
///
/// Files that fail to parse (invalid Rust, e.g. `r#"..."#` literals
/// straddling line boundaries that confuse a brittle pre-AST scanner —
/// not an issue for `syn::parse_file` which handles the language
/// grammar) contribute zero to the count. The fallback is intentional
/// (a parse error in a real workspace file is itself a separate bug
/// for the maker to fix, not a wiring-classifier issue).
fn ast_count(
    repo_root: &Path,
    cache: &ParsedFiles,
    token: &str,
    paths: &[&str],
    defining_file: Option<&str>,
) -> u32 {
    let files = list_files(repo_root, paths);
    let mut total: u32 = 0;
    for rel in &files {
        let Some(parsed) = cache.get(rel) else {
            continue;
        };
        let Some(file_ast) = parsed.ast.as_ref() else {
            continue;
        };
        let mut visitor = GhostReachVisitor::new(token);
        visitor.visit_file(file_ast);
        let mut contribution = visitor.production_callers;
        if let Some(df) = defining_file {
            if rel == df && contribution > 0 {
                contribution = contribution.saturating_sub(0);
            }
        }
        total = total.saturating_add(contribution);
    }
    total
}

/// Pre-parsed, per-scope production-caller index used by the main audit
/// loop to answer all 934 surface lookups without re-parsing the
/// workspace once per surface.
///
/// ## Why this exists (proc-macro2 SourceMap overflow)
///
/// `count_refs_ast` / `ast_count` parse every file in each of the 5
/// scope globs with `syn::parse_file` **for every surface**. proc-macro2
/// maintains a process-global thread-local `SourceMap` that assigns each
/// parsed file a monotonically-increasing `u32` byte-offset range and
/// never resets within the process. Running the per-surface AST scan
/// across ~934 surfaces re-parses hundreds of files 934 times, so the
/// cumulative character count overflows `u32` (~4.29e9) and panics
/// (`attempt to add with overflow` in `SourceMap::add_file`).
///
/// The file *set* per scope is CONSTANT across all surfaces (the globs
/// do not depend on the surface). So we parse each scope's files exactly
/// once, tallying EVERY reachable call/path/method/field token into a
/// `token -> production_callers` map, then answer each surface lookup
/// with a single `HashMap` get per scope. Total parses drop from
/// O(surfaces × files) to O(files), so the SourceMap grows only to
/// ~total-source-size (a few MB) — no overflow — and the run is far
/// faster.
///
/// **Behaviour equivalence.** The map is populated by
/// `AllTokensVisitor`, which applies the SAME counting and
/// ghost-reach classification rules as `GhostReachVisitor` (the
/// per-token visitor `ast_count` uses), only keyed by token name instead
/// of filtered to a single target. A lookup `index.get(token)` therefore
/// returns exactly the same value `ast_count(repo_root, token, paths,
/// None)` would return.
///
/// The per-surface `defining_file` def-site subtraction that `ast_count`
/// accepts is intentionally DROPPED here: it is a documented no-op
/// (`ast_count` subtracts `saturating_sub(0)` — the visitor never counts
/// a `pub fn <token>` definition line as a call), so omitting it yields
/// identical counts. See the note at the subtraction site in
/// `ast_count`.
/// Parse-once memo shared by every syn-based phase of the audit (scope
/// indices, floor-drop scan, class-2 gating). Before it, each phase re-read
/// and re-parsed the workspace on its own. A file that fails to parse keeps
/// its source (the text-based checks still run) with `ast = None`.
pub struct ParsedFiles {
    repo_root: PathBuf,
    files: std::cell::RefCell<HashMap<String, Option<std::rc::Rc<ParsedFile>>>>,
}

/// One workspace-relative source file, read once and parsed once.
pub struct ParsedFile {
    /// The file's text, read once.
    pub source: String,
    /// The syn AST, parsed once; `None` when the file does not parse.
    pub ast: Option<syn::File>,
}

impl ParsedFiles {
    /// An empty memo rooted at the workspace.
    pub fn new(repo_root: &Path) -> Self {
        ParsedFiles {
            repo_root: repo_root.to_path_buf(),
            files: std::cell::RefCell::new(HashMap::new()),
        }
    }

    /// The parsed file for a workspace-relative path; `None` if unreadable.
    pub fn get(&self, rel: &str) -> Option<std::rc::Rc<ParsedFile>> {
        if let Some(hit) = self.files.borrow().get(rel) {
            return hit.clone();
        }
        let input = crate::walk::read_source(&self.repo_root.join(rel))
            .expect("AP11 enrolled source must be readable and lexable");
        let source = input.original().to_owned();
        let ast = syn::parse_file(&source).ok();
        let parsed = Some(std::rc::Rc::new(ParsedFile { source, ast }));
        self.files
            .borrow_mut()
            .insert(rel.to_string(), parsed.clone());
        parsed
    }
}

/// Per-scope identifier → reference-count indices, built from one parse of
/// the workspace; every surface's reference counts are then hash lookups.
pub struct ScopeIndices {
    examples: HashMap<String, u32>,
    tests_phase: HashMap<String, u32>,
    tests_v23: HashMap<String, u32>,
    framework_callers: HashMap<String, u32>,
    tests_crate_local: HashMap<String, u32>,
    test_helper_callers: HashMap<String, u32>,
}

impl ScopeIndices {
    /// Parse every file in each of the 5 audit scopes exactly ONCE and
    /// build the aggregated `token -> production_callers` maps. This is
    /// the O(files) hoist that replaces the per-surface O(surfaces ×
    /// files) re-parsing in the main audit loop.
    /// Build from a shared parse cache (one `syn::parse_file` per file for the
    /// whole audit).
    fn build_with(repo_root: &Path, cache: &ParsedFiles) -> Self {
        ScopeIndices {
            examples: build_scope_index(
                repo_root,
                cache,
                &[
                    ":(glob)examples/*/src/**/*.rs",
                    ":(glob)crates/openapp-*/examples/**/*.rs",
                ],
            ),
            tests_phase: build_scope_index(repo_root, cache, &[":(glob)tests/**/phase*.rs"]),
            tests_v23: build_scope_index(repo_root, cache, &[":(glob)tests/**/v23_*.rs"]),
            framework_callers: build_scope_index(
                repo_root,
                cache,
                &[
                    ":(glob)crates/openapp-*/src/**/*.rs",
                    ":(glob)crates/openapp/src/**/*.rs",
                ],
            ),
            tests_crate_local: build_scope_index(
                repo_root,
                cache,
                &[
                    ":(glob)crates/openapp-*/tests/**/*.rs",
                    ":(glob)crates/openapp/tests/**/*.rs",
                ],
            ),
            test_helper_callers: build_test_helper_index(repo_root, cache),
        }
    }

    /// Answer one surface's [`RefCounts`] via five `HashMap` lookups —
    /// the O(1)-per-surface replacement for [`count_refs`] in the main
    /// audit loop. Behaviour-identical to
    /// `count_refs(repo_root, token, Some(defining_file))` on the
    /// default AST path (the def-site subtraction it drops is a no-op;
    /// see [`ScopeIndices`]).
    fn ref_counts(&self, token: &str) -> RefCounts {
        RefCounts {
            examples: self.examples.get(token).copied().unwrap_or(0),
            tests_phase: self.tests_phase.get(token).copied().unwrap_or(0),
            tests_v23: self.tests_v23.get(token).copied().unwrap_or(0),
            framework_callers: self.framework_callers.get(token).copied().unwrap_or(0),
            tests_crate_local: self.tests_crate_local.get(token).copied().unwrap_or(0),
        }
    }
}

/// Parse every file matching `paths` in `repo_root` ONCE and aggregate
/// every reachable token's production-caller count into a single
/// `token -> count` map. Files that fail to read/parse contribute zero
/// (same fallback as [`ast_count`]).
fn build_scope_index(
    repo_root: &Path,
    cache: &ParsedFiles,
    paths: &[&str],
) -> HashMap<String, u32> {
    let files = list_files(repo_root, paths);
    let mut index: HashMap<String, u32> = HashMap::new();
    for rel in &files {
        let Some(parsed) = cache.get(rel) else {
            continue;
        };
        let Some(file_ast) = parsed.ast.as_ref() else {
            continue;
        };
        let mut visitor = AllTokensVisitor::new();
        visitor.visit_file(file_ast);
        for (tok, count) in visitor.production_callers {
            let slot = index.entry(tok).or_insert(0);
            *slot = slot.saturating_add(count);
        }
    }
    index
}

fn build_test_helper_index(repo_root: &Path, cache: &ParsedFiles) -> HashMap<String, u32> {
    let roster = crate::roster::load(repo_root).expect("AP11 Cargo roster");
    let mut counts = HashMap::<String, u32>::new();
    for path in roster.source_files().expect("AP11 source walk") {
        let relative = crate::rel_posix(path.strip_prefix(&roster.root).expect("member source"));
        if !is_dev_only_helper_crate(&relative) {
            continue;
        }
        let Some(parsed) = cache.get(&relative) else {
            continue;
        };
        let Some(ast) = parsed.ast.as_ref() else {
            continue;
        };
        let mut calls = AllTokensVisitor::new();
        calls.visit_file(ast);
        for (name, n) in calls.production_callers {
            let count = counts.entry(name).or_insert(0);
            *count = count.saturating_add(n);
        }
    }
    counts
}

/// Enumerate workspace files matching `paths` via `git ls-files`.
/// Returns workspace-relative paths.
/// Dev-dependency-only helper crates (`crates/*-testkit/`, the former
/// `tests/common` modules) are test code: not a public surface to wire, and
/// not a production caller that wires anything. Excluded from every scope.
fn is_dev_only_helper_crate(rel: &str) -> bool {
    rel.split('/')
        .nth(1)
        .is_some_and(|c| c.ends_with("-testkit"))
        && rel.starts_with("crates/")
}

fn list_files(repo_root: &Path, paths: &[&str]) -> Vec<String> {
    let roster = crate::roster::load(repo_root).expect("AP11 Cargo roster");
    roster
        .source_files()
        .expect("AP11 source walk")
        .iter()
        .map(|path| crate::rel_posix(path.strip_prefix(&roster.root).expect("member source")))
        .filter(|relative| {
            !is_dev_only_helper_crate(relative)
                && paths
                    .iter()
                    .any(|pattern| crate::walk::glob_matches(pattern, relative))
        })
        .collect()
}

/// AST visitor that counts production-caller reaches to a named token
/// while classifying reaches inside `let _` / `let _<name>` binding
/// RHS as syntactic-only (ghost-token reaches per P4.20 #AUDIT-2).
///
/// **Counted positions** (production callers):
///   - `ExprCall` where the callee path's final segment ident == token
///     (e.g., `token(args)`, `module::token(args)`).
///   - `ExprMethodCall` where the method name == token
///     (e.g., `expr.token(args)`).
///
/// **NOT counted** (intentional under-counting; conservative):
///   - Bare path references (`let x = token;`) — these are not call
///     semantics; the AP#11 binding cares about whether the surface
///     is CALLED in production-reachable code.
///   - Macro invocations — `syn` does not parse macro bodies; tokens
///     inside `println!(...)` etc. are not seen. This is a documented
///     limitation; affected surfaces fall back to UNWIRED, which is
///     conservative (false-negative WIRED → loud fail, vs.
///     false-positive WIRED → silent miss).
///
/// **Ghost-token rejection.** When the visitor is descending into the
/// RHS of a `let _ = <expr>;` or `let _<ident> = <expr>;` binding,
/// `inside_ghost_let` is set. Reaches encountered while
/// `inside_ghost_let` is set increment `syntactic_only` instead of
/// `production_callers`.
struct GhostReachVisitor<'tok> {
    token: &'tok str,
    /// Reaches in non-ghost positions (counted toward wired).
    production_callers: u32,
    /// Reaches in `let _` / `let _<name>` RHS (counted but NOT
    /// contributing to wired).
    syntactic_only: u32,
    /// Stack depth — set to >0 while visiting a Local-RHS expression
    /// whose Local's pattern is ghost-shaped. A stack rather than a
    /// bool because nested `let _ = { let _ = inner(); outer() };`
    /// would otherwise leak state.
    ghost_depth: u32,
}

impl<'tok> GhostReachVisitor<'tok> {
    fn new(token: &'tok str) -> Self {
        Self {
            token,
            production_callers: 0,
            syntactic_only: 0,
            ghost_depth: 0,
        }
    }

    fn record_reach(&mut self) {
        if self.ghost_depth > 0 {
            self.syntactic_only = self.syntactic_only.saturating_add(1);
        } else {
            self.production_callers = self.production_callers.saturating_add(1);
        }
    }
}

/// Is `pat` a ghost-token binding pattern (`_` or `_<name>`)?
fn pat_is_ghost(pat: &syn::Pat) -> bool {
    // Only `let _ = …` (Pat::Wild — immediate drop) is a floor-drop; a NAMED
    // `let _guard = …` bind HOLDS the value (RAII) and is a genuine use. Kept in
    // sync with `is_ghost_pat`. `let (_, x) = …` is not ghost as a whole (`x` is a
    // real binding) — only a top-level `_` counts.
    matches!(pat, syn::Pat::Wild(_))
}

impl<'tok, 'ast> Visit<'ast> for GhostReachVisitor<'tok> {
    fn visit_local(&mut self, node: &'ast syn::Local) {
        // P4.20 #AUDIT-2 core: descend into the RHS init expression
        // under `ghost_depth` if the pattern is `_` / `_<name>`.
        let is_ghost = pat_is_ghost(&node.pat);
        if is_ghost {
            self.ghost_depth = self.ghost_depth.saturating_add(1);
        }
        // Walk the pattern (covers type annotations like
        // `let x: RegionsFile = ...` where `RegionsFile` lives in a
        // `PatType.ty` path, not the init expression itself).
        syn::visit::visit_pat(self, &node.pat);
        if let Some(init) = &node.init {
            // Walk the init expression (and any `else` block for
            // `let-else`).
            syn::visit::visit_local_init(self, init);
        }
        if is_ghost {
            self.ghost_depth = self.ghost_depth.saturating_sub(1);
        }
    }

    fn visit_path_segment(&mut self, node: &'ast syn::PathSegment) {
        // Match any path-segment ident equal to the target token.
        // Covers `module::token(...)`, `Type::token(...)`,
        // `let x = token;`, type uses `token<T>`, etc. — equivalent in
        // spirit to the pre-P4.20 `git grep -F <token>` but with the
        // ghost-reach classification layered on top.
        if node.ident == self.token {
            self.record_reach();
        }
        syn::visit::visit_path_segment(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        // Method-call name is NOT a path segment in `syn`'s grammar
        // (the `method` field is a bare `Ident`), so we record it
        // explicitly here. The receiver + turbofish + args are then
        // walked through the default visit.
        if node.method == self.token {
            self.record_reach();
        }
        syn::visit::visit_expr_method_call(self, node);
    }

    fn visit_member(&mut self, node: &'ast syn::Member) {
        // Field access `expr.token` — the field name is a `Member`,
        // not a path segment.
        if let syn::Member::Named(ident) = node {
            if ident == self.token {
                self.record_reach();
            }
        }
        syn::visit::visit_member(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        // Macro bodies are opaque `TokenStream` — `syn::parse_file`
        // does NOT recursively parse them as `Expr`. To preserve the
        // pre-P4.20 token-grep recall for tokens inside
        // `assert!(...)` / `println!(...)` / `dbg!(...)` (which is
        // where most __test-support call sites live), walk the macro's
        // token stream and count any `Ident` matching the target
        // token.
        //
        // Note: ghost-reach classification does NOT extend into macro
        // bodies (the `ghost_depth` is set by `visit_local` which
        // looks at the `Local.pat`; macros aren't expressions in the
        // surface grammar `syn` exposes). This is intentional: real
        // ghost-token reaches use a literal `let _ = ...` shape, not
        // `assert!(let _ = foo())`. If a future ghost-shape lives
        // inside a macro, it surfaces as a false-positive WIRED here,
        // which is the conservative direction.
        count_token_in_tokenstream(&node.tokens, self.token, &mut self.production_callers);
        syn::visit::visit_macro(self, node);
    }
}

/// Walk a `proc_macro2::TokenStream` recursively, incrementing
/// `counter` for each `Ident` whose name equals `token`. Used by
/// `GhostReachVisitor::visit_macro` to recover the call-site recall
/// the pre-P4.20 token-grep had for tokens inside macro bodies.
fn count_token_in_tokenstream(stream: &proc_macro2::TokenStream, token: &str, counter: &mut u32) {
    for tree in stream.clone() {
        match tree {
            proc_macro2::TokenTree::Ident(ident) => {
                if ident == token {
                    *counter = counter.saturating_add(1);
                }
            }
            proc_macro2::TokenTree::Group(group) => {
                count_token_in_tokenstream(&group.stream(), token, counter);
            }
            proc_macro2::TokenTree::Punct(_) | proc_macro2::TokenTree::Literal(_) => {}
        }
    }
}

/// Walk a `proc_macro2::TokenStream` recursively, incrementing the
/// per-ident-name counter in `counts` for EVERY `Ident` encountered.
/// The all-tokens analogue of [`count_token_in_tokenstream`], used by
/// [`AllTokensVisitor::visit_macro`] so a single parse tallies every
/// macro-body token instead of filtering to one target.
fn tally_tokens_in_tokenstream(
    stream: &proc_macro2::TokenStream,
    counts: &mut HashMap<String, u32>,
) {
    for tree in stream.clone() {
        match tree {
            proc_macro2::TokenTree::Ident(ident) => {
                let slot = counts.entry(ident.to_string()).or_insert(0);
                *slot = slot.saturating_add(1);
            }
            proc_macro2::TokenTree::Group(group) => {
                tally_tokens_in_tokenstream(&group.stream(), counts);
            }
            proc_macro2::TokenTree::Punct(_) | proc_macro2::TokenTree::Literal(_) => {}
        }
    }
}

/// All-tokens analogue of [`GhostReachVisitor`]: instead of counting
/// reaches to a single target `token`, it tallies the production-caller
/// count for EVERY reachable token into a `token -> count` map in a
/// single tree walk. Used by [`build_scope_index`] to build the
/// per-scope index that the main audit loop queries.
///
/// The counting and ghost-reach classification rules are IDENTICAL to
/// [`GhostReachVisitor`] (same visited positions, same `ghost_depth`
/// suppression of `let _ = ...` / `let _ident = ...` RHS reaches, same
/// macro-body ident recovery). For any token `t`, `production_callers
/// .get(t)` equals the `production_callers` a `GhostReachVisitor::new(t)`
/// would report over the same file. Keeping the two visitors in lockstep
/// is required for the index to be behaviour-equivalent to `ast_count`.
struct AllTokensVisitor {
    /// token-name -> reaches in non-ghost positions (wired count).
    production_callers: HashMap<String, u32>,
    /// Mirror of [`GhostReachVisitor::ghost_depth`]: >0 while visiting a
    /// ghost-shaped `Local`'s RHS; reaches recorded there are
    /// syntactic-only and NOT tallied.
    ghost_depth: u32,
}

impl AllTokensVisitor {
    fn new() -> Self {
        Self {
            production_callers: HashMap::new(),
            ghost_depth: 0,
        }
    }

    /// Record one reach to `name`. When inside a ghost-let RHS
    /// (`ghost_depth > 0`) the reach is syntactic-only and dropped, so
    /// this matches [`GhostReachVisitor::record_reach`] which routes such
    /// reaches to `syntactic_only` (never to `production_callers`).
    fn record_reach(&mut self, name: &str) {
        if self.ghost_depth > 0 {
            return;
        }
        let slot = self.production_callers.entry(name.to_string()).or_insert(0);
        *slot = slot.saturating_add(1);
    }
}

impl<'ast> Visit<'ast> for AllTokensVisitor {
    fn visit_local(&mut self, node: &'ast syn::Local) {
        // Mirror GhostReachVisitor::visit_local exactly.
        let is_ghost = pat_is_ghost(&node.pat);
        if is_ghost {
            self.ghost_depth = self.ghost_depth.saturating_add(1);
        }
        syn::visit::visit_pat(self, &node.pat);
        if let Some(init) = &node.init {
            syn::visit::visit_local_init(self, init);
        }
        if is_ghost {
            self.ghost_depth = self.ghost_depth.saturating_sub(1);
        }
    }

    fn visit_path_segment(&mut self, node: &'ast syn::PathSegment) {
        let name = node.ident.to_string();
        self.record_reach(&name);
        syn::visit::visit_path_segment(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        let name = node.method.to_string();
        self.record_reach(&name);
        syn::visit::visit_expr_method_call(self, node);
    }

    fn visit_member(&mut self, node: &'ast syn::Member) {
        if let syn::Member::Named(ident) = node {
            let name = ident.to_string();
            self.record_reach(&name);
        }
        syn::visit::visit_member(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        // Mirror GhostReachVisitor::visit_macro: macro-body idents are
        // tallied straight into production_callers (ghost-reach
        // classification does NOT extend into macro token streams).
        tally_tokens_in_tokenstream(&node.tokens, &mut self.production_callers);
        syn::visit::visit_macro(self, node);
    }
}

/// Broader reference count used by the canonical-5 self-test. Adds
/// production-caller counting inside `crates/openapp-*/src/`. This is a
/// raw fixed-string grep — the definition site is INCLUDED in the count
/// (e.g., `pub fn request_focus<W>...` itself contributes 1). The
/// self-test threshold is ≥1, so even definition-only would pass; the
/// useful signal is "did the count increase from definition-only to
/// definition+callers?" Maker discretion in P3.3.4b may strip the
/// definition site via a syntactic post-filter.
pub fn count_canonical_refs(
    repo_root: &Path,
    token: &str,
    indices: Option<&ScopeIndices>,
) -> CanonicalRefCounts {
    // Canonical self-test does NOT pin the surface's defining file
    // (we only know the grep token, not the source line), so we leave
    // same-file filtering off and let the broader scope count
    // everything. The canonical-5 surfaces have abundant production
    // callers regardless.
    // Scope indices (one workspace parse, shared with the main loop) when
    // available; the per-token full re-parse only on the explicit revert path.
    let narrow = match indices {
        Some(idx) => idx.ref_counts(token),
        None => count_refs(repo_root, token, None),
    };
    let production_callers = grep_count(
        repo_root,
        token,
        &[
            ":(glob)crates/openapp-*/src/**/*.rs",
            ":(glob)crates/openapp/src/**/*.rs",
        ],
    );
    CanonicalRefCounts {
        examples: narrow.examples,
        tests_phase: narrow.tests_phase,
        production_callers,
    }
}

/// Run `git grep -F -c -- <token> -- <paths>` and sum the per-file counts.
/// `git grep` returns one line per file as `<path>:<count>` when `-c` is
/// passed. Exit code 1 means "no matches" (NOT an error).
fn grep_count(repo_root: &Path, token: &str, paths: &[&str]) -> u32 {
    grep_count_inner(repo_root, token, paths, SelfRef::Keep)
}

/// Like `grep_count` but subtracts the single definition-site self-
/// reference from `defining_file` (if and only if `defining_file`
/// contributed ≥1 match). Used by `count_refs` for the framework
/// scope so a `pub fn foo()` definition that has zero non-definition
/// callers reports `framework_callers == 0` (truly unwired), but a
/// definition with one same-file caller reports `framework_callers == 1`
/// (wired by the same-file caller).
///
/// **Why subtract one instead of excluding the file entirely** (Fix A
/// rationale, P3.3.4b-fix2): a `pub fn` consumed only from within the
/// SAME file (e.g., a private-helper-called-from-same-file pattern
/// like `name_event_loop_init_failure` invoked inside `run_app` in
/// `app.rs`) was reported as UNWIRED pre-fix2 because the whole
/// defining file was filtered out. The fix counts the file but
/// subtracts the single line containing the definition itself.
///
/// **Caveat — multi-line `pub fn` signatures.** The subtraction
/// assumes ONE definition line per file per token. For a `pub fn`
/// whose signature spans multiple lines (signature wrapped across
/// lines), the fixed-string `git grep` for the identifier still
/// matches once per call site (the identifier appears once on the
/// definition line). For overloaded patterns where the same
/// identifier appears in multiple `pub fn` definitions in the same
/// file (unusual in Rust — usually requires generic or trait-method
/// reuse), the subtraction under-counts by (N_defs - 1). This is
/// documented as a known limitation; affected surfaces would have
/// `framework_callers` reading one lower than reality, which is the
/// CONSERVATIVE direction (false-negative WIRED → fail loud, vs.
/// false-positive WIRED → silent miss).
fn grep_count_with_self_subtract(
    repo_root: &Path,
    token: &str,
    paths: &[&str],
    defining_file: Option<&str>,
) -> u32 {
    match defining_file {
        Some(df) => grep_count_inner(repo_root, token, paths, SelfRef::SubtractOne(df)),
        None => grep_count_inner(repo_root, token, paths, SelfRef::Keep),
    }
}

/// Self-reference accounting mode for `grep_count_inner`.
#[derive(Copy, Clone)]
enum SelfRef<'a> {
    /// Count every match (used for `examples/`, `tests/phase*.rs`,
    /// `tests/v23_*.rs`, and crate-local tests scopes).
    Keep,
    /// Subtract exactly one match from the file at the given path (the
    /// definition-line self-reference). If the file does not appear in
    /// the grep output, the subtraction is a no-op.
    SubtractOne(&'a str),
}

/// Replace every comment and every string / char literal INTERIOR in
/// `source` with spaces, leaving the CODE bytes (and newlines) in place.
///
/// This is the comment-blind + string-literal-blind pre-filter for the
/// fixed-string caller scan. It handles `//` line comments, nesting
/// `/* … */` block comments, `"…"` / `b"…"` strings (with `\` escapes),
/// raw strings `r"…"` / `r#"…"#` / `br#"…"#`, and `'…'` char literals.
/// A lone `'` that does not open a char literal (a lifetime such as
/// `'a`, or a loop label `'outer:`) is left as code — lifetimes never
/// spell a multi-char surface identifier so this is harmless.
///
/// It mirrors the comment-stripping shape of
/// `audit_anti_vapor::strip_comments` but ALSO blanks string-literal
/// interiors (that helper deliberately keeps them), so an identifier
/// spelled inside a `"…"` literal does not read as a call site.
///
/// Delimiters are all ASCII, so the byte scanner never splits a
/// multi-byte UTF-8 code point (code bytes are copied through verbatim
/// in order; only ASCII spaces are substituted for stripped spans).
fn strip_comments_and_string_literals(source: &str) -> String {
    crate::walk::lex(source)
        .expect("audit source must lex")
        .code()
        .to_owned()
}

/// Count source LINES of `source` that contain the fixed string `token`
/// in a CODE position — i.e., after comments and string / char literals
/// are blanked out via [`strip_comments_and_string_literals`]. Mirrors
/// the matching-line semantics of `git grep -F -c` (one count per line,
/// not per occurrence) so the def-site self-subtraction stays exact,
/// but a `token` whose ONLY appearance on a line is inside a `//`
/// comment or a `"…"` literal contributes zero.
///
/// Audit doctrine (AP#11): a call site that lives only inside a comment
/// or a string literal is not a real production caller and MUST NOT
/// launder a surface from UNWIRED to WIRED.
fn count_code_token_lines(source: &str, token: &str) -> u32 {
    if token.is_empty() {
        return 0;
    }
    let code = strip_comments_and_string_literals(source);
    code.lines().filter(|line| line.contains(token)).count() as u32
}

fn grep_count_inner(repo_root: &Path, token: &str, paths: &[&str], self_ref: SelfRef) -> u32 {
    let mut total = 0u32;
    for rel in list_files(repo_root, paths) {
        let source = crate::walk::read_source(&repo_root.join(&rel)).expect("AP11 readable source");
        let content = source.original();
        let mut contribution = count_code_token_lines(content, token);
        if let SelfRef::SubtractOne(df) = self_ref {
            if rel == df {
                contribution = contribution.saturating_sub(1);
            }
        }
        total = total.saturating_add(contribution);
    }
    total
}

fn summary_push_verdict(
    summary: &mut String,
    verdict: &str,
    unwired: usize,
    wired: usize,
    deferred: usize,
) {
    summary.push_str(&format!(
        "[audit-ap11] verdict: {verdict} ({unwired} unwired surface(s); {wired} wired; {deferred} deferred via marker) [replayed]\n"
    ));
}

/// Key of the tree the audit reads: HEAD's tree id plus the bytes of every
/// modified / untracked file, plus the mode. `None` when git is unavailable
/// (then nothing is cached).
fn audit_cache_key(repo_root: &Path, mode: &str) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let tree = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["rev-parse", "HEAD^{tree}"])
        .output()
        .ok()?;
    if !tree.status.success() {
        return None;
    }
    let status = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["status", "--porcelain=v1", "--untracked-files=all"])
        .output()
        .ok()?;
    if !status.status.success() {
        return None;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    String::from_utf8_lossy(&tree.stdout).trim().hash(&mut h);
    mode.hash(&mut h);
    let mut dirty: Vec<String> = String::from_utf8_lossy(&status.stdout)
        .lines()
        .filter(|l| l.len() > 3)
        .map(|l| l[3..].trim().trim_matches('"').to_string())
        .collect();
    dirty.sort();
    for rel in dirty {
        rel.hash(&mut h);
        if let Ok(bytes) = std::fs::read(repo_root.join(&rel)) {
            bytes.hash(&mut h);
        }
    }
    Some(format!("{:016x}", h.finish()))
}

fn audit_cache_dir() -> PathBuf {
    std::env::temp_dir().join("openapp-audit-ap11")
}

fn audit_cache_read(key: &str) -> Option<(i32, String)> {
    let text = std::fs::read_to_string(audit_cache_dir().join(key)).ok()?;
    let (code, summary) = text.split_once('\n')?;
    Some((code.trim().parse().ok()?, summary.to_string()))
}

fn audit_cache_write(key: &str, code: i32, summary: &str) {
    let dir = audit_cache_dir();
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join(key), format!("{code}\n{summary}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_testkit_caller_wires_only_a_test_support_surface() {
        let file =
            syn::parse_file(r#"fn fixture(){ value.probe_tick(); let prose = "probe_tick()"; }"#)
                .unwrap();
        let mut calls = AllTokensVisitor::new();
        calls.visit_file(&file);
        let refs = calls
            .production_callers
            .get("probe_tick")
            .copied()
            .unwrap_or(0);
        assert_eq!(refs, 1, "a real call counts; prose does not");
        let gated = surface_is_test_support_gated(
            "#[cfg(any(test, feature=\"__test-support\"))]\npub fn probe_tick() {}",
            "probe_tick",
            2,
        );
        assert!(gated);
        let counts = with_test_helper_refs(
            RefCounts {
                examples: 0,
                tests_phase: 0,
                tests_v23: 0,
                framework_callers: 0,
                tests_crate_local: 0,
            },
            gated,
            refs,
        );
        assert_eq!(
            counts.framework_callers, 0,
            "testkit is never a shipping caller"
        );
        assert_eq!(
            counts.tests_crate_local, 1,
            "gated shim is reached by its real fixture adapter"
        );
        assert_eq!(
            with_test_helper_refs(
                RefCounts {
                    examples: 0,
                    tests_phase: 0,
                    tests_v23: 0,
                    framework_callers: 0,
                    tests_crate_local: 0
                },
                false,
                refs
            )
            .total(),
            0,
            "the same helper cannot wire an ungated API"
        );
    }

    #[test]
    fn a_production_or_mixed_cfg_is_not_test_only() {
        for cfg in [
            "not(test)",
            "not(any(test, feature=\"__test-support\"))",
            "any(test, feature=\"skia\")",
        ] {
            let source = format!("#[cfg({cfg})]\npub fn sample() {{}}");
            assert!(
                !surface_is_test_support_gated(&source, "sample", 2),
                "shipping possibility must not count as test-only: {cfg}"
            );
        }
    }

    // ─────────────────────────────────────────────────────────────────
    // CARD V4 — the fixed-string caller scan must be comment-blind AND
    // string-literal-blind. A `pub fn` whose only textual mention on a
    // line is inside a `//` / `/* */` comment or a `"…"` / raw / char
    // literal is NOT a call site and must contribute ZERO matching
    // lines. RED-first: revert `strip_comments_and_string_literals` to a
    // pass-through (or `count_code_token_lines` to a raw
    // `source.lines().filter(|l| l.contains(token))`) and each of the
    // "== 0" assertions below fires (the comment/literal line is
    // counted). AP#18 revert-replay evidence for the grep_count_inner
    // hunk lives here.
    // ─────────────────────────────────────────────────────────────────

    #[test]
    fn code_token_lines_preserves_escaped_newline_boundaries() {
        // This is a physical newline escaped inside a Rust string. The
        // scanner must blank the literal without merging distinct code lines.
        let source = concat!(
            "probe(); let text = \"hidden",
            "\\",
            "\n",
            "hidden\"; probe();"
        );
        assert_eq!(count_code_token_lines(source, "probe"), 2);
        assert_eq!(count_code_token_lines(source, "hidden"), 0);
        assert_eq!(
            strip_comments_and_string_literals(source).lines().count(),
            2
        );
    }

    #[test]
    fn code_token_lines_ignores_line_comment_only_mention() {
        let src = "// wires up progress_spinner() here\nlet a = 1;\n";
        assert_eq!(
            count_code_token_lines(src, "progress_spinner"),
            0,
            "a `progress_spinner` mention that lives ONLY inside a `//` \
             line comment must not count as a caller"
        );
    }

    #[test]
    fn code_token_lines_ignores_trailing_line_comment_mention() {
        // Real code on the line, but the ONLY `probe` token is in the
        // trailing comment — the code half has no `probe`, so 0.
        let src = "let a = 1; // see probe() for details\n";
        assert_eq!(count_code_token_lines(src, "probe"), 0);
    }

    #[test]
    fn code_token_lines_ignores_block_comment_mention() {
        let src =
            "let a = 1;\n/* multi\n   line probe() reference\n   still comment */\nlet b = 2;\n";
        assert_eq!(count_code_token_lines(src, "probe"), 0);
    }

    #[test]
    fn code_token_lines_ignores_string_and_raw_and_char_literal_mention() {
        let src = concat!(
            "let s = \"call probe() at startup\";\n",
            "let r = r#\"probe in a raw string\"#;\n",
            "let doc = r##\"nested # probe hash raw\"##;\n",
        );
        assert_eq!(
            count_code_token_lines(src, "probe"),
            0,
            "identifiers spelled inside string / raw-string literals are \
             not call sites"
        );
    }

    #[test]
    fn code_token_lines_counts_real_code_call_and_ignores_decorated_duplicates() {
        // One real code call; the same identifier ALSO appears in a
        // trailing comment and in a string literal on other lines. Only
        // the real code line counts (matching-LINE semantics).
        let src = concat!(
            "fn build() {\n",
            "    let w = probe();          // probe() again in comment\n",
            "    let _label = \"probe\";     // and a string literal\n",
            "}\n",
        );
        assert_eq!(
            count_code_token_lines(src, "probe"),
            1,
            "exactly one CODE line calls probe(); the comment + literal \
             duplicates must not add to the count"
        );
    }

    #[test]
    fn code_token_lines_keeps_lifetimes_as_code() {
        // A lone `'` opening a lifetime must NOT swallow the rest of the
        // line as a char literal — the real `probe` call still counts.
        let src = "fn f<'a>(x: &'a u32) { probe(x); }\n";
        assert_eq!(count_code_token_lines(src, "probe"), 1);
    }

    #[test]
    fn code_token_lines_empty_token_is_zero() {
        assert_eq!(count_code_token_lines("anything at all", ""), 0);
    }

    #[test]
    fn strip_preserves_code_blanks_comments_and_literals() {
        let src = "let x = foo(); // foo bar\nlet s = \"foo\";\n";
        let out = strip_comments_and_string_literals(src);
        // Code `foo()` survives; comment `foo bar` and literal `foo` are
        // blanked. Exactly one line still contains `foo`.
        assert_eq!(out.lines().filter(|l| l.contains("foo")).count(), 1);
        // Line structure (newlines) is preserved.
        assert_eq!(out.lines().count(), src.lines().count());
    }

    /// Fix A witness — the ghost-reach classifier treats ONLY `let _ = …`
    /// (Pat::Wild, immediate drop) as a floor-drop. A named underscore-prefixed
    /// bind `let _guard = …` HOLDS the value (RAII) and is a genuine reach — the
    /// fix that stopped `push_subscription_owner` (reached only via
    /// `let _owner_scope = …`) from being reported unwired, while keeping the
    /// `let _ = unwired_fn;` gaming vector rejected.
    #[test]
    fn ghost_pat_only_wildcard_is_floor_drop_not_named_underscore_bind() {
        let pat_of = |src: &str| -> syn::Pat {
            let block: syn::Block = syn::parse_str(&format!("{{ {src} }}")).expect("parse block");
            match block.stmts.into_iter().next().expect("one stmt") {
                syn::Stmt::Local(l) => l.pat,
                _ => panic!("expected a let-binding"),
            }
        };
        // `let _ = …` — the discard / gaming vector — stays a floor-drop.
        assert!(
            is_ghost_pat(&pat_of("let _ = f();")),
            "`let _ = …` must be a floor-drop"
        );
        assert!(
            pat_is_ghost(&pat_of("let _ = f();")),
            "pat_is_ghost agrees on `let _ = …`"
        );
        // `let _guard = …` — RAII hold — is a genuine use, NOT a floor-drop.
        assert!(
            !is_ghost_pat(&pat_of("let _guard = f();")),
            "`let _guard = …` HOLDS the value (RAII); not a floor-drop"
        );
        assert!(
            !pat_is_ghost(&pat_of("let _guard = f();")),
            "pat_is_ghost agrees on `let _guard = …`"
        );
        // A plainly-named bind is obviously not a floor-drop.
        assert!(!is_ghost_pat(&pat_of("let g = f();")));
        assert!(!pat_is_ghost(&pat_of("let g = f();")));
    }

    /// Fix B witness — a paint body that reads the theme by handing the whole
    /// cascade to a helper (`cascade_with_accessibility(&ctx.theme, …)` /
    /// `resolve_chrome_paint(&ctx.theme)`, the blessed ARCH §8.4.1 idiom) is NOT
    /// theme-blind, while a hardcoded-color paint body IS flagged.
    #[test]
    fn theme_blind_credits_cascade_helper_pass_but_flags_hardcoded() {
        let cascade_body = r#"
struct W;
impl W {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let computed = cascade_with_accessibility(&ctx.theme, &base, prefs);
        let ink = computed.color;
        let para = LaidOutParagraph::from_simple_string("hi", 12.0, ink);
        ctx.painter.draw_paragraph(&para, bounds.origin);
    }
}
"#;
        let chrome_body = r#"
struct W;
impl W {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let (_bg, text_color) = resolve_chrome_paint(&ctx.theme);
        let para = LaidOutParagraph::from_simple_string("hi", 12.0, text_color);
        ctx.painter.draw_paragraph(&para, bounds.origin);
    }
}
"#;
        let hardcoded_body = r#"
struct W;
impl W {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let fg = Color::rgb(0xFF, 0xFF, 0xFF);
        let para = LaidOutParagraph::from_simple_string("hi", 12.0, fg);
        ctx.painter.draw_paragraph(&para, bounds.origin);
    }
}
"#;
        assert!(
            scan_source_for_theme_blind_widgets("w.rs", cascade_body).is_empty(),
            "cascade_with_accessibility(&ctx.theme, …) reads the theme; must NOT be flagged"
        );
        assert!(
            scan_source_for_theme_blind_widgets("w.rs", chrome_body).is_empty(),
            "resolve_chrome_paint(&ctx.theme) reads the theme; must NOT be flagged"
        );
        assert!(
            !scan_source_for_theme_blind_widgets("w.rs", hardcoded_body).is_empty(),
            "a hardcoded-color paint body reads no theme; MUST be flagged theme-blind"
        );
    }

    /// Card `w3-03` witness — `PaintCtx` has THREE theme doors: the cascaded
    /// `ctx.theme` field, the resolved-`Theme` `ctx.app_theme()` accessor and
    /// its backing `pub app_theme` field. A paint body whose every ink and fill
    /// is a ROLE read through `ctx.app_theme()` (TabPanel since w3-03) is NOT
    /// theme-blind; a body that opens no door at all still IS (negative
    /// control).
    #[test]
    fn theme_blind_credits_every_paint_ctx_theme_door_but_flags_no_door() {
        let accessor_body = r#"
struct W;
impl W {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let app = ctx.app_theme();
        let para = LaidOutParagraph::from_simple_string("hi", 12.0, app.on_background);
        ctx.painter.draw_paragraph(&para, bounds.origin);
    }
}
"#;
        let field_body = r#"
struct W;
impl W {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let ink = ctx.app_theme.on_background;
        let para = LaidOutParagraph::from_simple_string("hi", 12.0, ink);
        ctx.painter.draw_paragraph(&para, bounds.origin);
    }
}
"#;
        let no_door_body = r#"
struct W;
impl W {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let app = Theme::light();
        let para = LaidOutParagraph::from_simple_string("hi", 12.0, app.on_background);
        ctx.painter.draw_paragraph(&para, bounds.origin);
    }
}
"#;
        assert!(
            scan_source_for_theme_blind_widgets("w.rs", accessor_body).is_empty(),
            "ctx.app_theme() reads the resolved theme; must NOT be flagged"
        );
        assert!(
            scan_source_for_theme_blind_widgets("w.rs", field_body).is_empty(),
            "ctx.app_theme.<role> reads the resolved theme; must NOT be flagged"
        );
        assert!(
            !scan_source_for_theme_blind_widgets("w.rs", no_door_body).is_empty(),
            "a paint body that builds its own Theme opens no PaintCtx door; MUST be flagged"
        );
    }

    /// Equivalence guard for the P4.20 SourceMap-overflow fix: the
    /// hoisted per-scope `ScopeIndices` MUST return, for every token,
    /// exactly what the trusted per-token AST path `count_refs(..,
    /// None)` returns. If these ever diverge the audit verdict would
    /// silently shift, so this pins the refactor to be behaviour-
    /// preserving over the REAL workspace.
    ///
    /// Runs against the live checkout (not a synthetic fixture) so it
    /// exercises the actual scope globs the audit uses. Chooses a mix of
    /// tokens the audit currently reports as wired AND unwired, plus a
    /// token that certainly does not exist (must be 0 on both paths).
    #[test]
    fn scope_index_matches_per_token_count_refs() {
        let repo_root = match super::find_repo_root() {
            Some(r) => r,
            None => return, // not in a workspace checkout; skip.
        };
        let cache = ParsedFiles::new(&repo_root);
        let indices = ScopeIndices::build_with(&repo_root, &cache);
        // Representative tokens across the reported verdict + a
        // guaranteed-absent one. `count_refs` with `None` performs the
        // no-op def-site subtraction, so it equals the index lookup.
        let tokens = [
            "from_svg_bytes",              // retired (icon-intent): absent
            "app_config_dir",              // reported unwired
            "with_app_id",                 // reported unwired
            "jump_to_for_test",            // reported unwired (test-only)
            "request_focus",               // canonical, heavily wired
            "focus_next",                  // canonical, wired
            "paint",                       // ubiquitous method call
            "new",                         // ubiquitous
            "layout",                      // common
            "capabilities_for_test",       // executable crate-local native witness
            "__token_that_cannot_exist__", // absent -> 0 on both paths
        ];
        for tok in tokens {
            let i = indices.ref_counts(tok);
            let c = count_refs_ast_with(&repo_root, &cache, tok, None);
            // RefCounts is not PartialEq (public type; avoid changing
            // its derives), so compare the five scope fields directly.
            let same = i.examples == c.examples
                && i.tests_phase == c.tests_phase
                && i.tests_v23 == c.tests_v23
                && i.framework_callers == c.framework_callers
                && i.tests_crate_local == c.tests_crate_local;
            assert!(
                same,
                "ScopeIndices::ref_counts diverged from count_refs for token `{tok}`: \
                 index={i:?} count_refs={c:?}"
            );
        }
        assert!(
            indices.ref_counts("capabilities_for_test").examples > 0,
            "crate-local executable examples must count; a diagnostic's definition alone must not"
        );
    }

    #[test]
    fn extract_pub_fn_simple() {
        let (k, n) = extract_pub_surface("pub fn foo() -> u32 {").unwrap();
        assert_eq!(k, SurfaceKind::Fn);
        assert_eq!(n, "foo");
    }

    #[test]
    fn extract_pub_fn_with_generics() {
        let (k, n) = extract_pub_surface("pub fn foo<T: Trait>(x: T) -> T {").unwrap();
        assert_eq!(k, SurfaceKind::Fn);
        assert_eq!(n, "foo");
    }

    #[test]
    fn extract_pub_struct_unit() {
        let (k, n) = extract_pub_surface("pub struct Bar;").unwrap();
        assert_eq!(k, SurfaceKind::Struct);
        assert_eq!(n, "Bar");
    }

    #[test]
    fn extract_pub_struct_generic() {
        let (k, n) = extract_pub_surface("pub struct Bar<T> {").unwrap();
        assert_eq!(k, SurfaceKind::Struct);
        assert_eq!(n, "Bar");
    }

    #[test]
    fn extract_pub_trait() {
        let (k, n) = extract_pub_surface("pub trait Frob: Send {").unwrap();
        assert_eq!(k, SurfaceKind::Trait);
        assert_eq!(n, "Frob");
    }

    #[test]
    fn extract_pub_enum() {
        let (k, n) = extract_pub_surface("pub enum Color { Red, Green }").unwrap();
        assert_eq!(k, SurfaceKind::Enum);
        assert_eq!(n, "Color");
    }

    #[test]
    fn extract_pub_crate_visibility() {
        let (k, n) = extract_pub_surface("pub(crate) fn helper() {").unwrap();
        assert_eq!(k, SurfaceKind::Fn);
        assert_eq!(n, "helper");
    }

    #[test]
    fn extract_pub_in_path_visibility() {
        let (k, n) = extract_pub_surface("pub(in crate::foo) fn helper() {").unwrap();
        assert_eq!(k, SurfaceKind::Fn);
        assert_eq!(n, "helper");
    }

    #[test]
    fn extract_pub_async_fn() {
        let (k, n) = extract_pub_surface("pub async fn fetch() {").unwrap();
        assert_eq!(k, SurfaceKind::Fn);
        assert_eq!(n, "fetch");
    }

    #[test]
    fn extract_pub_unsafe_fn() {
        let (k, n) = extract_pub_surface("pub unsafe fn raw_call() {").unwrap();
        assert_eq!(k, SurfaceKind::Fn);
        assert_eq!(n, "raw_call");
    }

    #[test]
    fn extract_skips_non_pub() {
        assert!(extract_pub_surface("fn private() {}").is_none());
        assert!(extract_pub_surface("    let x = pub_fake;").is_none());
    }

    #[test]
    fn parse_diff_finds_added_pub_fn() {
        let diff = "\
diff --git a/crates/openapp-foo/src/lib.rs b/crates/openapp-foo/src/lib.rs
index 1111111..2222222 100644
--- a/crates/openapp-foo/src/lib.rs
+++ b/crates/openapp-foo/src/lib.rs
@@ -10,0 +11 @@ existing
+pub fn new_thing() -> u32 { 0 }
";
        let v = parse_diff_for_new_surfaces(diff);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "new_thing");
        assert_eq!(v[0].kind, SurfaceKind::Fn);
        assert_eq!(v[0].file, "crates/openapp-foo/src/lib.rs");
    }

    #[test]
    fn parse_diff_skips_doc_comments() {
        let diff = "\
diff --git a/crates/openapp-foo/src/lib.rs b/crates/openapp-foo/src/lib.rs
--- a/crates/openapp-foo/src/lib.rs
+++ b/crates/openapp-foo/src/lib.rs
@@ -10,0 +11,2 @@
+/// Example: `pub fn fake_in_doc() {}`
+// pub fn also_fake() {}
";
        let v = parse_diff_for_new_surfaces(diff);
        assert!(v.is_empty(), "doc-comment pub fn should be ignored");
    }

    #[test]
    fn parse_diff_multiple_files() {
        let diff = "\
diff --git a/crates/openapp-a/src/lib.rs b/crates/openapp-a/src/lib.rs
--- a/crates/openapp-a/src/lib.rs
+++ b/crates/openapp-a/src/lib.rs
@@ -1,0 +2 @@
+pub struct A;
diff --git a/crates/openapp-b/src/lib.rs b/crates/openapp-b/src/lib.rs
--- a/crates/openapp-b/src/lib.rs
+++ b/crates/openapp-b/src/lib.rs
@@ -3,0 +4 @@
+pub trait B {}
";
        let v = parse_diff_for_new_surfaces(diff);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "A");
        assert_eq!(v[0].kind, SurfaceKind::Struct);
        assert_eq!(v[0].file, "crates/openapp-a/src/lib.rs");
        assert_eq!(v[1].name, "B");
        assert_eq!(v[1].kind, SurfaceKind::Trait);
        assert_eq!(v[1].file, "crates/openapp-b/src/lib.rs");
    }

    #[test]
    fn surface_kind_label() {
        assert_eq!(SurfaceKind::Fn.label(), "fn");
        assert_eq!(SurfaceKind::Struct.label(), "struct");
        assert_eq!(SurfaceKind::Trait.label(), "trait");
        assert_eq!(SurfaceKind::Enum.label(), "enum");
    }

    #[test]
    fn ref_counts_total_sums() {
        let c = RefCounts {
            examples: 3,
            tests_phase: 5,
            tests_v23: 2,
            framework_callers: 4,
            tests_crate_local: 6,
        };
        assert_eq!(c.total(), 20);
        let z = RefCounts {
            examples: 0,
            tests_phase: 0,
            tests_v23: 0,
            framework_callers: 0,
            tests_crate_local: 0,
        };
        assert_eq!(z.total(), 0);
    }

    // ---- P3.3.4b additions: AP#11-DEFERRED marker + extended scope ----

    #[test]
    fn extract_ap11_deferred_marker_canonical() {
        let r = extract_ap11_deferred_marker("// AP#11-DEFERRED: hi-DPI V-23 obs follow-on");
        assert_eq!(r.as_deref(), Some("hi-DPI V-23 obs follow-on"));
    }

    #[test]
    fn extract_ap11_deferred_marker_no_space_after_slashes() {
        let r = extract_ap11_deferred_marker("//AP#11-DEFERRED: tight");
        assert_eq!(r.as_deref(), Some("tight"));
    }

    #[test]
    fn extract_ap11_deferred_marker_doc_comment_style() {
        let r = extract_ap11_deferred_marker("/// AP#11-DEFERRED: from rustdoc");
        assert_eq!(r.as_deref(), Some("from rustdoc"));
    }

    #[test]
    fn extract_ap11_deferred_marker_no_colon() {
        // Tolerate missing colon — the keyword alone is enough.
        let r = extract_ap11_deferred_marker("// AP#11-DEFERRED no-colon reason");
        assert_eq!(r.as_deref(), Some("no-colon reason"));
    }

    #[test]
    fn extract_ap11_deferred_marker_empty_reason() {
        let r = extract_ap11_deferred_marker("// AP#11-DEFERRED:");
        assert_eq!(r.as_deref(), Some("(no reason provided)"));
    }

    #[test]
    fn extract_ap11_deferred_marker_negative_cases() {
        assert!(extract_ap11_deferred_marker("// random comment").is_none());
        assert!(extract_ap11_deferred_marker("// AP#11 unrelated").is_none());
        // Marker keyword must match case-sensitively.
        assert!(extract_ap11_deferred_marker("// ap#11-deferred: lowercase").is_none());
    }

    #[test]
    fn parse_diff_captures_deferred_marker() {
        let diff = "\
diff --git a/crates/openapp-foo/src/lib.rs b/crates/openapp-foo/src/lib.rs
--- a/crates/openapp-foo/src/lib.rs
+++ b/crates/openapp-foo/src/lib.rs
@@ -10,0 +11,2 @@
+// AP#11-DEFERRED: ships as harness API; consumer follows in P3.3.4c
+pub fn with_scale_factor() {}
";
        let v = parse_diff_for_new_surfaces(diff);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "with_scale_factor");
        assert_eq!(
            v[0].deferred_reason.as_deref(),
            Some("ships as harness API; consumer follows in P3.3.4c")
        );
    }

    #[test]
    fn parse_diff_deferred_marker_does_not_carry_across_blanks() {
        // A blank line (non-pub, non-comment) between the marker and
        // the `pub fn` line breaks the carry-over — the surface is
        // NOT deferred.
        let diff = "\
diff --git a/crates/openapp-foo/src/lib.rs b/crates/openapp-foo/src/lib.rs
--- a/crates/openapp-foo/src/lib.rs
+++ b/crates/openapp-foo/src/lib.rs
@@ -10,0 +11,3 @@
+// AP#11-DEFERRED: stale marker
+let x = 1;
+pub fn after_blank() {}
";
        let v = parse_diff_for_new_surfaces(diff);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "after_blank");
        assert!(v[0].deferred_reason.is_none());
    }

    #[test]
    fn parse_diff_deferred_marker_does_not_carry_across_comments() {
        // A non-marker comment between the marker and the `pub fn`
        // also breaks the carry-over.
        let diff = "\
diff --git a/crates/openapp-foo/src/lib.rs b/crates/openapp-foo/src/lib.rs
--- a/crates/openapp-foo/src/lib.rs
+++ b/crates/openapp-foo/src/lib.rs
@@ -10,0 +11,3 @@
+// AP#11-DEFERRED: stale
+/// rustdoc summary
+pub fn after_doc() {}
";
        let v = parse_diff_for_new_surfaces(diff);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "after_doc");
        assert!(v[0].deferred_reason.is_none());
    }

    #[test]
    fn parse_diff_deferred_marker_does_not_carry_across_hunks() {
        // A new hunk boundary resets the pending-deferred state.
        let diff = "\
diff --git a/crates/openapp-foo/src/lib.rs b/crates/openapp-foo/src/lib.rs
--- a/crates/openapp-foo/src/lib.rs
+++ b/crates/openapp-foo/src/lib.rs
@@ -10,0 +11,1 @@
+// AP#11-DEFERRED: dropped at hunk boundary
@@ -50,0 +51,1 @@
+pub fn in_next_hunk() {}
";
        let v = parse_diff_for_new_surfaces(diff);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "in_next_hunk");
        assert!(v[0].deferred_reason.is_none());
    }

    #[test]
    fn parse_diff_undeferred_surface_default_is_none() {
        let diff = "\
diff --git a/crates/openapp-foo/src/lib.rs b/crates/openapp-foo/src/lib.rs
--- a/crates/openapp-foo/src/lib.rs
+++ b/crates/openapp-foo/src/lib.rs
@@ -10,0 +11 @@
+pub fn no_marker() {}
";
        let v = parse_diff_for_new_surfaces(diff);
        assert_eq!(v.len(), 1);
        assert!(v[0].deferred_reason.is_none());
    }
}
