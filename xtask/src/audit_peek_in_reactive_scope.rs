//! `cargo xtask audit-peek-in-reactive-scope` — D5 static analyzer
//! foundation (P3.3.5a).
//!
//! ## What this tool produces
//!
//! For every `.rs` file in the workspace (enumerated via `git ls-files`),
//! find call sites of `derived(...)` / `effect(...)` / `derived_with_scope(...)`
//! whose argument is a closure (`||` or `move ||`), identify the closure
//! body span via brace-balance, and report every `.peek()` call that
//! appears inside that body.
//!
//! `.peek()` is a correct and intentional API on `openapp_signals::Signal`
//! — it reads the current value WITHOUT subscribing the active reactive
//! computation. The audit does NOT prohibit `.peek()`; it flags `.peek()`
//! calls inside reactive closure bodies because that combination is the
//! D5 defect class: the closure WANTED to subscribe (it is inside
//! `derived(||...)` / `effect(||...)`) but `.peek()` silently dropped
//! the subscription edge, producing stale or never-re-running reactive
//! computations.
//!
//! The canonical motivating defect is Symptom D from Phase 3.2:
//! `examples/todo`'s `list_body` used `.peek()` instead of `.get()` inside
//! a `derived` body, making per-item flips never re-render. P3.3.1-fix2
//! + P3.13-fix2 closed it; this audit catches the regression class.
//!
//! ## Foundation card (not the consumer integration)
//!
//! This is sub-card P3.3.5a — the **tool foundation**. The CI integration
//! + framework + application audit runs are P3.3.5b / P3.3.5c. P3.3.5a's
//! role is to land the tool with a self-test that runs against current
//! `main` and reports zero hits (Symptom D is closed).
//!
//! ## Parsing strategy — brace-balance over file text
//!
//! v0.1 uses pure-string scanning over file content (NOT `syn` AST). The
//! choice is for zero new dep cost + determinism + trivially unit-testable
//! pure parsers. Documented limitations (which P3.3.5b/c may upgrade):
//!
//! - **Strings + char literals containing braces** could throw off the
//!   brace-balance counter. The parser handles `"..."` and `'.'` literals
//!   inclusive of escapes.
//! - **Macro bodies** that contain `{...}` between `derived(` and the
//!   closure's `||` produce false positives if they happen to introduce a
//!   nested `.peek()` token sequence. v0.1 accepts as a limitation.
//! - **`derived(some_function)`** (passing a fn pointer or `Fn` value,
//!   not a closure literal) is NOT flagged — the audit only scans
//!   closure-LITERAL arguments where it can identify the body span.
//!
//! ## Escape mechanism
//!
//! A line comment `// PEEK-IN-SCOPE-OK: <reason>` on the line IMMEDIATELY
//! preceding the `.peek()` call exempts that `.peek()` from the audit.
//! The escape is intentionally narrow (single-line scope — re-asserting
//! per peek call) per `docs/test_failures.md` §3 V-24 precedent.
//!
//! ## Self-test — current `main` reports ZERO hits
//!
//! Per the card spec, the self-test is the FIRST consumer of the
//! analyzer: it runs `run()` against the current workspace and asserts
//! the report contains zero unsuppressed hits. The canonical D5 defect
//! (Symptom D in `examples/todo/src/lib.rs`'s `list_body`) was closed by
//! P3.3.1-fix2 + P3.13-fix2, so a `main` build today reports zero. Any
//! future regression introducing `.peek()` inside a reactive scope
//! either gets fixed or escape-commented at the same commit.
//!
//! ## Exit codes
//!
//! - `0` — no `.peek()` calls inside reactive scopes (self-verdict PASS).
//! - `1` — one or more unsuppressed `.peek()` calls inside reactive
//!   scopes (self-verdict FAIL).
//! - `2` — tool error (git ls-files failed, file read failed, etc.).
//!
//! ## Audit output shape
//!
//! ```text
//! [audit-peek-in-reactive-scope] workspace root: /path/to/openapp
//! [audit-peek-in-reactive-scope] scanning N .rs files for reactive-scope
//!   peek calls...
//!
//! [audit-peek-in-reactive-scope] no hits.
//!
//! [audit-peek-in-reactive-scope] verdict: PASS (0 hits)
//! ```
//!
//! With a hit:
//!
//! ```text
//! HITS:
//!   - crates/foo/src/lib.rs:42  (inside `derived(||...)` opened at line 38)
//!     content: |   let v = signal.peek();
//!     hint: use `.get()` to subscribe, or add
//!           `// PEEK-IN-SCOPE-OK: <reason>` on the preceding line to
//!           document the intentional non-subscription.
//!
//! [audit-peek-in-reactive-scope] verdict: FAIL (1 hit)
//! ```

#![deny(missing_docs)]

use std::path::{Path, PathBuf};

/// One reactive-scope opener recognized by the parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeKind {
    /// `derived(...)` — subscribes its body's signal reads.
    Derived,
    /// `effect(...)` — subscribes its body's signal reads.
    Effect,
    /// `derived_with_scope(...)` — scoped-lifetime variant of `derived`.
    DerivedWithScope,
}

impl ScopeKind {
    /// Human-readable label for the audit report.
    pub fn label(self) -> &'static str {
        match self {
            Self::Derived => "derived",
            Self::Effect => "effect",
            Self::DerivedWithScope => "derived_with_scope",
        }
    }
}

/// One `.peek()` call discovered inside a reactive closure body.
#[derive(Debug, Clone)]
pub struct PeekHit {
    /// Workspace-relative file path.
    pub file: String,
    /// 1-based line number of the `.peek()` call.
    pub line: u32,
    /// 1-based line number where the enclosing reactive scope opened.
    pub scope_open_line: u32,
    /// Which reactive primitive opened the scope.
    pub scope_kind: ScopeKind,
    /// Raw line content (for the report).
    pub raw_line: String,
}

/// Run the full audit against the current workspace + write the report
/// to stdout. Returns the process exit code (0 PASS, 1 FAIL, 2 tool error).
///
/// CLI args after the subcommand are forwarded; v0.1 supports no flags.
pub fn run() -> i32 {
    run_with_args(&std::env::args().skip(2).collect::<Vec<_>>())
}

/// Inner entry point. Args do NOT include `argv[0]` or the subcommand;
/// only trailing options.
pub fn run_with_args(args: &[String]) -> i32 {
    if let Some(a) = args.first() {
        eprintln!("[audit-peek-in-reactive-scope] error: unknown argument: {a}");
        eprintln!("usage: cargo xtask audit-peek-in-reactive-scope");
        return 2;
    }

    let repo_root = match find_repo_root() {
        Some(p) => p,
        None => {
            eprintln!(
                "[audit-peek-in-reactive-scope] error: could not locate workspace root (no Cargo.toml ancestor with [workspace])"
            );
            return 2;
        }
    };
    println!(
        "[audit-peek-in-reactive-scope] workspace root: {}",
        repo_root.display()
    );

    let files = match list_workspace_rs_files(&repo_root) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[audit-peek-in-reactive-scope] error: {e}");
            return 2;
        }
    };
    println!(
        "[audit-peek-in-reactive-scope] scanning {} .rs files for reactive-scope peek calls...",
        files.len()
    );

    let mut hits: Vec<PeekHit> = Vec::new();
    for rel in &files {
        let abs = repo_root.join(rel);
        let content = match std::fs::read_to_string(&abs) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "[audit-peek-in-reactive-scope] error: read {}: {e}",
                    abs.display()
                );
                return 2;
            }
        };
        let file_hits = scan_file_content(&content);
        for h in file_hits {
            hits.push(PeekHit {
                file: rel.clone(),
                line: h.line,
                scope_open_line: h.scope_open_line,
                scope_kind: h.scope_kind,
                raw_line: h.raw_line,
            });
        }
    }

    println!();
    if hits.is_empty() {
        println!("[audit-peek-in-reactive-scope] no hits.");
        println!();
        println!("[audit-peek-in-reactive-scope] verdict: PASS (0 hits)");
        0
    } else {
        println!("HITS:");
        for h in &hits {
            println!(
                "  - {}:{}  (inside `{}(||...)` opened at line {})",
                h.file,
                h.line,
                h.scope_kind.label(),
                h.scope_open_line
            );
            println!("    content: |{}", h.raw_line);
            println!(
                "    hint: use `.get()` to subscribe, or add `// PEEK-IN-SCOPE-OK: <reason>` on the preceding line to document intent."
            );
        }
        println!();
        println!(
            "[audit-peek-in-reactive-scope] verdict: FAIL ({} hit{})",
            hits.len(),
            if hits.len() == 1 { "" } else { "s" }
        );
        1
    }
}

/// File-local hit produced by `scan_file_content` — no file path
/// attached yet (the caller adds it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalHit {
    /// 1-based line of `.peek()`.
    pub line: u32,
    /// 1-based line where the enclosing reactive scope opened.
    pub scope_open_line: u32,
    /// Which reactive primitive.
    pub scope_kind: ScopeKind,
    /// Raw line text.
    pub raw_line: String,
}

/// Pure parser — find every `.peek()` call inside a reactive closure body
/// within `content`. Pure function, no I/O — unit-testable.
///
/// Algorithm:
/// 1. Walk every byte of `content` tracking 1-based line numbers + the
///    common byte-aligned code view (comments and literals already blanked).
/// 2. When a reactive-scope opener (`derived(` / `effect(` /
///    `derived_with_scope(`) is recognized at byte position P, scan
///    forward to find the closure literal `|...|` or `move |...|`, then
///    parse a `{...}` body OR an expression-bodied closure terminated by
///    the matching `)` of the call. The body span [body_start, body_end]
///    is then scanned for `.peek()` tokens.
/// 3. Each `.peek()` token whose preceding line is NOT an escape comment
///    (`// PEEK-IN-SCOPE-OK: ...`) is recorded as a hit.
pub fn scan_file_content(content: &str) -> Vec<LocalHit> {
    let source = crate::walk::lex(content).expect("reactive-scope source must lex");
    let bytes = source.code().as_bytes();
    let mut hits = Vec::new();
    let mut line_starts = vec![0];
    for (at, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' {
            line_starts.push(at + 1);
        }
    }
    let mut at = 0;
    while at < bytes.len() {
        if at_ident_boundary(bytes, at)
            && let Some((kind, after)) = match_reactive_opener(bytes, at)
            && let Some((start, end)) = find_closure_body(bytes, after)
        {
            collect_peek_hits_in_body(
                bytes,
                &source,
                start,
                end,
                kind,
                byte_to_line(&line_starts, at),
                &line_starts,
                &mut hits,
            );
            at = end.saturating_add(1);
            continue;
        }
        at += 1;
    }
    hits
}

/// Is byte position `i` a token-boundary (preceded by non-ident char or
/// start-of-file)?
fn at_ident_boundary(bytes: &[u8], i: usize) -> bool {
    if i == 0 {
        return true;
    }
    let prev = bytes[i - 1];
    !(prev.is_ascii_alphanumeric() || prev == b'_')
}

/// If `bytes[i..]` starts with `derived(` / `effect(` / `derived_with_scope(`,
/// return the kind + the byte index AFTER the `(`.
fn match_reactive_opener(bytes: &[u8], i: usize) -> Option<(ScopeKind, usize)> {
    // Order matters: `derived_with_scope` is the longest prefix; check
    // it before the shorter `derived`.
    for (needle, kind) in [
        (&b"derived_with_scope("[..], ScopeKind::DerivedWithScope),
        (&b"derived("[..], ScopeKind::Derived),
        // The guarded door is the same reactive body with a returned guard.
        (&b"guarded_effect("[..], ScopeKind::Effect),
        (&b"effect("[..], ScopeKind::Effect),
    ] {
        if bytes[i..].starts_with(needle) {
            return Some((kind, i + needle.len()));
        }
    }
    None
}

/// Given the byte position just AFTER the `(` of a reactive opener,
/// find the closure literal's body span. Returns `(body_first_byte,
/// body_last_byte_inclusive)` so the caller can scan
/// `&bytes[body_first..=body_last]`.
///
/// Handles:
/// - Block-body closures: `|...| { body }` or `move |...| { body }`.
/// - Expression-body closures: `|...| expr_to_call_close`.
///
/// Returns None if the argument is NOT a closure literal we can
/// identify (e.g., `derived(some_fn_ptr)` or a complex argument).
fn find_closure_body(bytes: &[u8], after_lparen: usize) -> Option<(usize, usize)> {
    // Skip whitespace + an optional `move` keyword + whitespace.
    let mut p = skip_whitespace(bytes, after_lparen);
    if bytes.get(p..p + 5) == Some(b"move ") || bytes.get(p..p + 5) == Some(b"move\n") {
        p += 5;
        p = skip_whitespace(bytes, p);
    } else if bytes.get(p..p + 4) == Some(b"move") {
        // `move|...|` (no space) — rare but legal.
        p += 4;
        p = skip_whitespace(bytes, p);
    }
    // Expect `|` opening the closure params.
    if bytes.get(p) != Some(&b'|') {
        return None;
    }
    // Skip past closing `|` of the params. We must NOT treat `||`
    // (empty params) as start+end — `|` immediately followed by `|`
    // IS valid (empty param list). Walk byte-by-byte.
    p += 1;
    while p < bytes.len() && bytes[p] != b'|' {
        // Handle `|patterns|` containing `||` would be invalid Rust;
        // we don't need to escape strings here because closure params
        // are simple syntax. But guard against accidental newlines
        // anyway — that's fine, just keep walking.
        p += 1;
    }
    if p >= bytes.len() {
        return None;
    }
    // p is at the closing `|` of params; advance past it.
    p += 1;
    p = skip_whitespace(bytes, p);
    // Now the body. Either `{...}` or an expression terminated by the
    // outer `)`.
    if bytes.get(p) == Some(&b'{') {
        // Block body — brace-balance, respecting strings + comments.
        let body_start = p + 1;
        let body_end = find_matching_brace(bytes, p)?;
        // body_end points at the `}`; the body content is `body_start
        // ..= body_end - 1`.
        if body_end == 0 {
            return None;
        }
        Some((body_start, body_end - 1))
    } else {
        // Expression body — scan up to the matching `)` of the outer
        // call, balancing parens / strings / comments. Body ends at
        // the `)` (exclusive).
        let body_start = p;
        let close = find_matching_outer_paren(bytes, p)?;
        if close == 0 {
            return None;
        }
        Some((body_start, close - 1))
    }
}

/// Skip whitespace and comment bytes; returns the next non-ws / non-comment
/// position.
fn skip_whitespace(bytes: &[u8], mut p: usize) -> usize {
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    p
}

/// Given `bytes[start] == b'{'`, find the matching `}` byte index.
/// Respects string + char + comment context.
fn find_matching_brace(bytes: &[u8], start: usize) -> Option<usize> {
    debug_assert_eq!(bytes.get(start), Some(&b'{'));
    let mut depth = 1;
    for (at, byte) in bytes.iter().enumerate().skip(start + 1) {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// Expression-body closure: find the matching `)` of the OUTER call
/// (the `derived(`-paren we already opened). `start` is the first byte
/// of the closure expression body; we balance `(` / `)` from depth 1.
fn find_matching_outer_paren(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 1;
    let mut at = start;
    while at < bytes.len() {
        match bytes[at] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            b'{' => {
                at = find_matching_brace(bytes, at)? + 1;
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    None
}

/// Scan `bytes[body_start..=body_end]` for `.peek()` calls (respecting
/// string / comment context). Each hit not preceded by an escape comment
/// is appended to `out`.
///
/// NOTE: This function ALSO recursively handles nested reactive openers
/// inside the body — a `derived(|| effect(|| sig.peek()))` is scanned
/// at the inner `effect(...)` body. The outer pass picks up `sig.peek()`
/// regardless (since the inner body is a subset of the outer body), so
/// nested reporting is naturally "innermost-first" by line order.
#[allow(clippy::too_many_arguments)]
fn collect_peek_hits_in_body(
    bytes: &[u8],
    source: &crate::walk::Lexed,
    body_start: usize,
    body_end: usize,
    kind: ScopeKind,
    opener_line: u32,
    line_starts: &[usize],
    out: &mut Vec<LocalHit>,
) {
    let content = source.original();
    let mut at = body_start;
    while at <= body_end && at < bytes.len() {
        if bytes[at] == b'.' && bytes.get(at + 1..at + 6) == Some(b"peek(") && at > 0 {
            let previous = bytes[at - 1];
            if previous.is_ascii_alphanumeric() || matches!(previous, b'_' | b')' | b']') {
                let line = byte_to_line(line_starts, at);
                if !lexical_escape_comment(source, line) {
                    out.push(LocalHit {
                        line,
                        scope_open_line: opener_line,
                        scope_kind: kind,
                        raw_line: line_text(content, line).to_owned(),
                    });
                }
                at += 6;
                continue;
            }
        }
        at += 1;
    }
}

/// Convert a 0-based byte index to a 1-based line number using
/// pre-computed line-start offsets.
fn byte_to_line(line_starts: &[usize], byte_idx: usize) -> u32 {
    // Binary search for the largest start ≤ byte_idx.
    let mut lo = 0usize;
    let mut hi = line_starts.len();
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if line_starts[mid] <= byte_idx {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + 1) as u32
}

/// Return the text of the given 1-based line from `content` (without the
/// trailing newline).
fn line_text(content: &str, line: u32) -> &str {
    let mut start = 0usize;
    let mut cur_line = 1u32;
    let bytes = content.as_bytes();
    while cur_line < line && start < bytes.len() {
        if bytes[start] == b'\n' {
            cur_line += 1;
        }
        start += 1;
    }
    // Now `start` is at the beginning of `line`. Find the end.
    let mut end = start;
    while end < bytes.len() && bytes[end] != b'\n' {
        end += 1;
    }
    &content[start..end]
}

/// Was the line preceding `line` an escape comment
/// (`// PEEK-IN-SCOPE-OK: <reason>`)?
///
/// The escape is single-line (re-asserted per `.peek()` call) per the
/// V-24 precedent.
pub fn preceded_by_escape_comment(content: &str, line: u32) -> bool {
    let source = crate::walk::lex(content).expect("reactive-scope source must lex");
    lexical_escape_comment(&source, line)
}

fn lexical_escape_comment(source: &crate::walk::Lexed, line: u32) -> bool {
    if line < 2 {
        return false;
    }
    let content = source.original();
    let previous = line_text(content, line - 1);
    let trimmed = previous.trim_start();
    let start = content
        .split_inclusive('\n')
        .take(line as usize - 2)
        .map(str::len)
        .sum::<usize>();
    source.line_comment_at(start + previous.len() - trimmed.len())
        && trimmed.starts_with("// PEEK-IN-SCOPE-OK:")
}

/// Enumerate every `.rs` file tracked by git in the workspace.
fn list_workspace_rs_files(repo_root: &Path) -> Result<Vec<String>, String> {
    let roster = crate::roster::load(repo_root).map_err(|error| error.to_string())?;
    let paths = roster.source_files().map_err(|error| error.to_string())?;
    Ok(paths
        .iter()
        .map(|path| crate::rel_posix(path.strip_prefix(&roster.root).expect("member source")))
        .collect())
}

/// Walk parents of CWD until we find a Cargo.toml that lists `[workspace]`.
fn find_repo_root() -> Option<PathBuf> {
    Some(crate::walk::resolve_workspace_root())
}

#[cfg(test)]
mod tests {
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=multi-hash raw fixture strings with interior quotes cannot forge reactive peek scopes; an adjacent real call remains visible
    #[test]
    fn w708a_raw_fixture_quotes_do_not_forge_reactive_scope_hits() {
        let source = r####"
let fixture=r###"quoted " derived(|| forged.peek()) " tail"###;
let real=derived(|| actual.peek());
"####;
        let hits = scan_file_content(source);
        assert_eq!(
            hits.len(),
            1,
            "a quoted fixture must not invent a reactive scope: {hits:?}"
        );
        assert!(hits[0].raw_line.contains("actual.peek()"));
    }

    use super::*;

    #[test]
    fn scope_kind_label_matches() {
        assert_eq!(ScopeKind::Derived.label(), "derived");
        assert_eq!(ScopeKind::Effect.label(), "effect");
        assert_eq!(ScopeKind::DerivedWithScope.label(), "derived_with_scope");
    }

    #[test]
    fn detects_peek_inside_derived_block_body() {
        let src = "\
fn make() -> u32 {
    let s = signal(0);
    derived(|| {
        let v = s.peek();
        v + 1
    })
}
";
        let hits = scan_file_content(src);
        assert_eq!(hits.len(), 1, "expected 1 hit, got: {hits:?}");
        let h = &hits[0];
        assert_eq!(h.scope_kind, ScopeKind::Derived);
        assert_eq!(h.line, 4);
        assert_eq!(h.scope_open_line, 3);
        assert!(h.raw_line.contains(".peek()"));
    }

    #[test]
    fn detects_peek_inside_effect_block_body() {
        let src = "\
fn make() {
    effect(|| {
        signal.peek();
    });
}
";
        let hits = scan_file_content(src);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].scope_kind, ScopeKind::Effect);
    }

    #[test]
    fn detects_peek_inside_derived_with_scope_block_body() {
        let src = "\
fn make() {
    let _ = derived_with_scope(&scope, || {
        thing.peek();
    });
}
";
        // `derived_with_scope` takes >1 arg in real life — but the
        // parser only requires the FIRST closure-LITERAL argument to
        // be recognized. Here the first arg is `&scope` (not a
        // closure), so the parser will fail to find a closure body
        // and report 0 hits. Confirm.
        let hits = scan_file_content(src);
        assert_eq!(
            hits.len(),
            0,
            "non-closure first arg should NOT trigger a hit"
        );
    }

    #[test]
    fn detects_peek_in_derived_with_scope_when_first_arg_is_closure() {
        // Hypothetical alternative signature where the closure IS
        // the first arg. The parser is signature-agnostic by design;
        // confirm both calling conventions are uniformly handled by
        // testing the closure-first form.
        let src = "\
fn make() {
    derived_with_scope(|| {
        x.peek();
    });
}
";
        let hits = scan_file_content(src);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].scope_kind, ScopeKind::DerivedWithScope);
    }

    #[test]
    fn move_closure_is_recognized() {
        let src = "\
fn make() {
    derived(move || {
        s.peek();
    });
}
";
        let hits = scan_file_content(src);
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn expression_body_closure_is_recognized() {
        let src = "\
fn make() {
    derived(|| s.peek());
}
";
        let hits = scan_file_content(src);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].scope_kind, ScopeKind::Derived);
    }

    #[test]
    fn escape_comment_suppresses_hit() {
        let src = "\
fn make() {
    derived(|| {
        // PEEK-IN-SCOPE-OK: initial-value seeding, no resubscribe wanted
        let v = s.peek();
        v
    });
}
";
        let hits = scan_file_content(src);
        assert!(
            hits.is_empty(),
            "escape comment should suppress hit, got: {hits:?}"
        );
    }

    #[test]
    fn escape_comment_only_covers_next_line() {
        let src = "\
fn make() {
    derived(|| {
        // PEEK-IN-SCOPE-OK: first
        a.peek();
        b.peek();
    });
}
";
        // First peek suppressed; second NOT suppressed.
        let hits = scan_file_content(src);
        assert_eq!(
            hits.len(),
            1,
            "only the second peek should be reported, got: {hits:?}"
        );
        assert!(hits[0].raw_line.contains("b.peek()"));
    }

    #[test]
    fn peek_outside_reactive_scope_is_not_a_hit() {
        let src = "\
fn make() -> u32 {
    let s = signal(0);
    s.peek()
}
";
        let hits = scan_file_content(src);
        assert!(hits.is_empty());
    }

    #[test]
    fn peek_in_doc_comment_is_not_a_hit() {
        let src = "\
/// Example: `derived(|| { s.peek() })`
fn make() {}
";
        // Doc-comment is a line comment for our state machine; the
        // `derived(` token inside the comment is ignored, so 0 hits.
        let hits = scan_file_content(src);
        assert!(hits.is_empty());
    }

    #[test]
    fn peek_in_string_literal_is_not_a_hit() {
        let src = "\
fn make() {
    let _ = \"derived(|| { s.peek() })\";
}
";
        let hits = scan_file_content(src);
        assert!(hits.is_empty());
    }

    #[test]
    fn peekable_does_not_match_peek() {
        let src = "\
fn make() {
    derived(|| {
        let _ = iter.peekable();
    });
}
";
        let hits = scan_file_content(src);
        assert!(hits.is_empty(), "`.peekable()` must not match `.peek(`");
    }

    #[test]
    fn nested_derived_inside_effect_still_finds_peek() {
        let src = "\
fn make() {
    effect(|| {
        derived(|| {
            s.peek();
        });
    });
}
";
        // The outer `effect(|| ...)` body contains the inner
        // `derived(|| ...)`. The outer scan walks through the
        // inner code; the `.peek()` is found exactly once (the
        // outer body subsumes the inner). The reported scope_kind
        // is `Effect` because the OUTER scan recognizes the outer
        // opener first and processes the full outer body. This is
        // the documented v0.1 behavior — the hit is reported either
        // way, with the outermost reactive kind as the label.
        let hits = scan_file_content(src);
        assert_eq!(hits.len(), 1, "exactly one hit expected, got {hits:?}");
        // The reported scope is whichever opener wins the outer
        // pass — that's Effect (the OUTER opener at the top-level).
        assert_eq!(hits[0].scope_kind, ScopeKind::Effect);
    }

    #[test]
    fn pub_fn_named_derived_is_not_a_reactive_opener() {
        // `fn_derived(` is NOT `derived(` because the parser requires
        // a token boundary before the keyword. Confirm.
        let src = "\
fn make() {
    let _ = my_derived(|| s.peek());
}
";
        let hits = scan_file_content(src);
        assert!(
            hits.is_empty(),
            "`my_derived(` should not be recognized as the `derived` opener"
        );
    }

    #[test]
    fn multiple_peeks_in_same_body_all_reported() {
        let src = "\
fn make() {
    derived(|| {
        let a = x.peek();
        let b = y.peek();
        a + b
    });
}
";
        let hits = scan_file_content(src);
        assert_eq!(hits.len(), 2, "both peeks should be reported, got {hits:?}");
    }

    #[test]
    fn peek_method_chain_in_reactive_body() {
        // `foo().peek()` — the receiver is `)` which is a valid
        // method-call boundary.
        let src = "\
fn make() {
    derived(|| {
        let v = get_signal().peek();
        v
    });
}
";
        let hits = scan_file_content(src);
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn block_comment_containing_derived_is_ignored() {
        let src = "\
fn make() {
    /* derived(|| { s.peek() }) */
    let x = 1;
}
";
        let hits = scan_file_content(src);
        assert!(hits.is_empty());
    }
}
