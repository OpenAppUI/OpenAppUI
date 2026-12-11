//! tests/seam_palette_promotion_no_literals.rs
//!
//! **P3.7.1 ship-gate.** Walk every `crates/*/src/*.rs` file under the
//! workspace, apply the production-paint grep filter from
//! `docs/build/phase3.7/p3-7-1-palette-promotion-comprehensive.md` §3.D,
//! and assert the surviving `Color::rgb(...)` / `Color::rgba(...)`
//! literal count is ZERO. Production paint MUST consume
//! `openapp_style::palette::*` constants exclusively.
//!
//! ## What this asserts (Acceptance Criterion #4 from the card)
//!
//! Walking via [`walkdir`]-equivalent recursion through
//! `crates/*/src/`, every `.rs` file is read and split into lines. A
//! line is flagged as a violation if it contains `Color::rgb(...)` /
//! `Color::rgba(...)` AND is NOT one of the documented exemptions:
//!
//! - inside the `palette.rs` module itself (the canonical hex
//!   definitions; the only allowed literal-color file in production
//!   paint paths).
//! - inside a `#[cfg(test)]`-gated block, OR a `#[cfg(any(test,
//!   feature = "__test-support"))]`-gated block (the test asserts
//!   palette identity against literals; circular references would
//!   defeat the load-bearing contract per AP#18).
//! - inside a `src/test_support/` subdirectory.
//! - a channel-rebuild pattern — a call whose COLOR CHANNELS are all
//!   non-literal expressions (`c.r()`, `mix(a, b)`, `255 - c.r()`,
//!   `r as u8`, `if is_dark { 0 } else { 255 }`, ...). These repack
//!   runtime values (cascaded colors, parsed bytes, hash-derived
//!   bytes); a literal ALPHA argument alone does not anchor a palette
//!   hue and does not flag.
//! - a `// PALETTE-EXEMPT: <reason>` marker on the literal's line or
//!   any of the six preceding lines (mirrors the `AP#11-DEFERRED`
//!   marker pattern) — used by the documented residual classes:
//!   luminance-contrast / WCAG forced-color poles, measurement-only
//!   shaping colors, the devtools chrome palette (deliberately
//!   self-contained), HSV-picker gradient anchors, parser spec
//!   tables, and openapp-paint's own constants (which cannot
//!   reference openapp-style — dependency inversion).
//! - rustdoc lines and comments (string/char-literal contents and
//!   comments are blanked before scanning).
//!
//! ## Why this test must stay
//!
//! Per AP#18 BINDING, this test is load-bearing: reverting any palette
//! swap (re-inlining a literal in production paint) flips the test
//! RED immediately, blocking the regression.
//!
//! ## Mirrors `tests/phase3_3_audit_ap11.rs`
//!
//! Same "walk production code + filter + assert zero hits" shape,
//! using inline filtering rather than shelling to `xtask`. The
//! palette ship-gate is comparatively lightweight — a single
//! grep-class predicate over ~150 production paint files — and does
//! not warrant the overhead of a dedicated xtask subcommand at this
//! phase.

// SEAM-TEST-TAXONOMY: cell=foundation-palette; kind=ship-gate; mechanism=grep-asserts-zero-color-literals-outside-palette

use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn no_color_rgb_literals_in_production_paint_paths() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let crates_root = Path::new(manifest_dir).join("crates");
    assert!(
        crates_root.is_dir(),
        "P3.7.1 ship-gate: expected `crates/` directory at workspace root \
         `{}`. Run this test from the workspace `tests/` package or via \
         `cargo test --workspace`.",
        manifest_dir
    );

    let workspace =
        xtask::roster::load(Path::new(manifest_dir)).expect("palette audit Cargo targets");
    let test_only = xtask::feature_test_inventory::test_only_workspace_sources(&workspace)
        .expect("declared test-only module ancestry")
        .into_iter()
        .collect();
    let mut violations: Vec<String> = Vec::new();
    let mut files_scanned = 0usize;
    // Walk each top-level `crates/<name>/` directory and dive into
    // its `src/` subdir only. Integration tests live under
    // `crates/<name>/tests/` and are out of scope (they routinely
    // construct sentinel `Color::rgb(...)` values for assertions).
    if let Ok(read) = fs::read_dir(&crates_root) {
        for crate_entry in read.flatten() {
            let crate_dir = crate_entry.path();
            if !crate_dir.is_dir() {
                continue;
            }
            // `*-testkit` crates are dev-dependency-only test helpers (the former
            // `tests/common` modules, compiled once); they are test code, not a
            // production paint surface, and carry sentinel literals by design.
            if crate_dir
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with("-testkit"))
            {
                continue;
            }
            let src_dir = crate_dir.join("src");
            if !src_dir.is_dir() {
                continue;
            }
            visit(&src_dir, &test_only, &mut files_scanned, &mut violations);
        }
    }

    if !violations.is_empty() {
        eprintln!(
            "---- P3.7.1 ship-gate: {} production `Color::rgb(...)` / \
             `Color::rgba(...)` literal violation(s) (scanned {} files) ----",
            violations.len(),
            files_scanned
        );
        for v in &violations {
            eprintln!("{v}");
        }
        eprintln!("---- end violation list ----");
    }

    assert!(
        violations.is_empty(),
        "P3.7.1 BINDING: {} production-code `Color::rgb(...)` / \
         `Color::rgba(...)` literal(s) survived the palette promotion. \
         Production paint surfaces MUST consume \
         `openapp_style::palette::*` constants exclusively. See \
         `docs/build/design_tokens.md` for the catalog. To add a new \
         color: (1) extend `crates/openapp-style/src/palette.rs` with a \
         new `pub const`, (2) consume it at the call site, (3) update \
         `docs/build/design_tokens.md`. See \
         `docs/build/phase3.7/p3-7-1-palette-promotion-comprehensive.md` \
         §3.D for the audit's exemption rules.",
        violations.len()
    );
}

fn visit(
    dir: &Path,
    test_only: &std::collections::BTreeSet<PathBuf>,
    files_scanned: &mut usize,
    violations: &mut Vec<String>,
) {
    let read = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for entry in read.flatten() {
        let path = entry.path();
        // Skip target / build directories defensively.
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            if name == "target" || name.starts_with('.') {
                continue;
            }
        }
        if path.is_dir() {
            // The `test_support` subdirectories under `crates/*/src/`
            // are test-side infrastructure and host literal colors
            // by design (e.g., `golden.rs`'s sentinel paints). They
            // are explicitly out of the ship-gate's scope.
            if path.components().any(|c| c.as_os_str() == "test_support") {
                continue;
            }
            visit(&path, test_only, files_scanned, violations);
            continue;
        }
        if path.extension().and_then(|s| s.to_str()) != Some("rs") {
            continue;
        }
        if test_only.contains(&path.canonicalize().expect("palette source file")) {
            continue;
        }
        // Don't scan `palette.rs` itself — that file IS the canonical
        // home for the literals.
        if path.file_name().and_then(|s| s.to_str()) == Some("palette.rs") {
            continue;
        }
        scan_file(&path, files_scanned, violations);
    }
}

fn scan_file(path: &PathBuf, files_scanned: &mut usize, violations: &mut Vec<String>) {
    *files_scanned += 1;
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return,
    };

    // A separately compiled module can declare its own test-only boundary.
    // Match the inner cfg attribute, never a filename or a comment.
    if test_only_module(&content) {
        return;
    }

    let raw_lines: Vec<&str> = content.lines().collect();

    // Sanitize each line: blank out string/char-literal contents and
    // comments so (a) brace counting is not corrupted by braces inside
    // strings/comments (the pre-2026-07 scanner drifted on those and
    // mis-classified `#[cfg(test)] mod tests` interiors as production),
    // and (b) `Color::rgb(...)` mentions inside strings or comments are
    // not flagged.
    let lexed = xtask::walk::lex(&content).expect("source-presence input must lex");
    let sanitized = lexed.code();
    let lines: Vec<&str> = sanitized.lines().collect();

    // Track the cfg-gated test-block state as we walk sanitized lines.
    let mut in_test_mod = false;
    let mut test_mod_depth: i32 = 0;
    let mut brace_depth: i32 = 0;
    let mut prev_was_cfg_test: bool = false;

    for (idx, line) in lines.iter().enumerate() {
        let line = *line;
        let trimmed = line.trim_start();

        let opens = line.matches('{').count() as i32;
        let closes = line.matches('}').count() as i32;

        // Test-mod cfg detection. Any `#[cfg(...)]` that mentions
        // `test` (either the bare `test` cfg or `feature =
        // "__test-support"`) qualifies the next item / mod as exempt
        // from production-paint discipline.
        let this_is_cfg_test = (trimmed.starts_with("#[cfg(") || trimmed.starts_with("#[cfg_attr"))
            && (trimmed.contains("test") || trimmed.contains("test_support"))
            || trimmed.starts_with("#[test]");

        // If we just saw a `#[cfg(test)]`-class line and now a `mod
        // ... {` or `fn ... {` opens, enter test scope for that block.
        // Do NOT re-enter while already inside one — a `#[test] fn`
        // nested in a `#[cfg(test)] mod` would otherwise shrink the
        // scope to the fn and drop the enclosing mod (its non-`#[test]`
        // helper fns would then misread as production).
        if prev_was_cfg_test && !in_test_mod {
            let is_mod = trimmed.starts_with("mod ")
                || trimmed.starts_with("pub mod ")
                || trimmed.starts_with("pub(crate) mod ");
            let is_fn = trimmed.starts_with("fn ")
                || trimmed.starts_with("pub fn ")
                || trimmed.starts_with("pub(crate) fn ")
                || trimmed.starts_with("pub(super) fn ");
            if is_mod || is_fn {
                in_test_mod = true;
                test_mod_depth = brace_depth + opens; // depth AFTER this line's opens
            }
        }

        let in_test = in_test_mod;

        // Per-line `// PALETTE-EXEMPT: ...` marker allowlist. The
        // marker must appear on the same line as the literal OR on
        // any of the six immediately-preceding lines (a typical
        // multi-line explanation spans 3-5 comment lines + a blank).
        // Mirrors the AP#11-DEFERRED marker pattern used by `xtask
        // audit-ap11`. Checked on the RAW lines (markers live in
        // comments, which sanitization blanks out).
        let exempt_marker_window = idx.saturating_sub(6)..=idx;
        let marker_present = exempt_marker_window.clone().any(|i| {
            raw_lines
                .get(i)
                .is_some_and(|l| l.contains("PALETTE-EXEMPT"))
        });

        if !in_test && !marker_present && line_has_literal_color_call(&lines, idx) {
            violations.push(format!(
                "{}:{}:{}",
                path.display(),
                idx + 1,
                raw_lines.get(idx).map_or("", |l| l.trim_end())
            ));
        }

        // Update brace depth after classification.
        brace_depth += opens - closes;
        if in_test_mod && brace_depth < test_mod_depth {
            in_test_mod = false;
        }

        prev_was_cfg_test = this_is_cfg_test;
    }
}

// Heat 3 / U5-4: `sanitize_source` (a hand-rolled byte walker blanking comments
// and string / brace-char literals) is retired — the one lexer's `code()` view
// (`xtask::walk`) blanks every comment and literal at its byte offsets.

/// Returns true iff sanitized line `idx` contains a `Color::rgb(...)`
/// / `Color::rgba(...)` call whose COLOR CHANNELS include at least one
/// pure numeric literal. Calls whose channels are all expressions
/// (`c.r()`, `mix(a, b)`, `255 - c.r()`, `r as u8`, `r * 0x11`,
/// `if is_dark { 0 } else { 255 }`, ...) repack runtime values — the
/// documented channel-rebuild exemption — and are NOT violations,
/// regardless of a literal ALPHA argument (an alpha-only literal does
/// not anchor a palette hue).
///
/// Multi-line calls are handled by joining subsequent sanitized lines
/// until the call's parentheses balance.
fn line_has_literal_color_call(lines: &[&str], idx: usize) -> bool {
    let line = lines[idx];
    let call_start = match line
        .find("Color::rgb(")
        .or_else(|| line.find("Color::rgba("))
    {
        Some(p) => p,
        None => return false,
    };

    // Join lines from the call's opening paren until parens balance
    // (bounded lookahead — a Color call never spans more than ~8 lines).
    let mut joined = String::new();
    let mut depth = 0i32;
    let mut started = false;
    'outer: for l in lines.iter().skip(idx).take(8) {
        let slice: &str = if joined.is_empty() {
            &l[call_start..]
        } else {
            l
        };
        for c in slice.chars() {
            if c == '(' {
                depth += 1;
                started = true;
            } else if c == ')' {
                depth -= 1;
            }
            joined.push(c);
            if started && depth == 0 {
                break 'outer;
            }
        }
        joined.push(' ');
    }

    // Extract the top-level argument list between the first `(` and
    // its matching `)`.
    let open = match joined.find('(') {
        Some(p) => p,
        None => return false,
    };
    let args_str = &joined[open + 1..joined.len().saturating_sub(1)];

    // Split top-level commas.
    let mut args = Vec::<String>::new();
    let mut cur = String::new();
    let mut d = 0i32;
    for c in args_str.chars() {
        match c {
            '(' | '[' => d += 1,
            ')' | ']' => d -= 1,
            ',' if d == 0 => {
                args.push(cur.trim().to_string());
                cur = String::new();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        args.push(cur.trim().to_string());
    }

    // The first three arguments are the color channels (alpha, if
    // present, is arg 4 — a literal alpha alone is not a palette hue).
    args.iter().take(3).any(|a| is_pure_numeric_literal(a))
}

/// `255`, `0xFF`, `0x1A`, `128` — a bare numeric literal token
/// (optionally underscore-separated). Expressions containing
/// identifiers, method calls, or operators are NOT pure literals.
fn is_pure_numeric_literal(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() {
        return false;
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit() || c == '_');
    }
    s.chars().all(|c| c.is_ascii_digit() || c == '_')
}

fn test_only_module(source: &str) -> bool {
    let syntax = syn::parse_file(source).expect("paint source must parse");
    syntax.attrs.iter().any(|a| {
        matches!(a.style, syn::AttrStyle::Inner(_))
            && a.path().is_ident("cfg")
            && matches!(&a.meta,syn::Meta::List(list) if list.tokens.to_string()=="test")
    })
}
#[test]
fn an_external_test_boundary_requires_an_actual_inner_attribute() {
    assert!(test_only_module("#![cfg(test)] fn fixture(){}"));
    for source in [
        "// #![cfg(test)]\nfn production(){}",
        "#[cfg(test)] fn fixture(){} fn production(){}",
        "#![cfg(any(test,feature=\"production\"))] fn production(){}",
    ] {
        assert!(
            !test_only_module(source),
            "a partial or comment boundary cannot hide production: {source}"
        );
    }
}
