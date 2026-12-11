//! Heat 3 lane C (RichDocArea) — AP#15 source-census arms
//! (`docs/build/style-axes/reports/heat3/PLAN.md`).
//!
//! Each arm scans production source with the one source-presence lexer
//! (`xtask::walk::lex`: comments blanked, inline `#[cfg(test)] mod` bodies
//! blanked), reports `file:line — what`, keeps no allow list, and is GREEN only
//! at zero.
//!
//! - Chords: RichDocArea's formatting table (`apply_formatting_key`) decodes
//!   through U5-3's EXACT chord match (`ModifierMatch::Exact`), not a
//!   hand-spelled `modifiers.command()` guard (Superset: ⌃⌘B bolded).
//! - Holds (re-pointed by the heat-3 follow-up, owner 2026-10-21): RichDocArea's
//!   text drags hold the I-beam until release, like the editors' — the gesture
//!   hold never takes the cursorless `ctx.hold_pointer_gesture()`.
//! - U5-19: the table grid line is a `HairlineStyle` part
//!   (`RichDocArea::table_rule_style`); no `TABLE_BORDER` constant is read
//!   anywhere in production source (one resolved width: the doc layout index's
//!   accessor).
//! - U5-20: an exhaustive `TableSizing` mode (policy P1: it round-trips through
//!   `DocTable::sizing`, so the app matches it) replaces G86's implicit
//!   `width: Option<f32>`; `TABLE_COL_DEFAULT_WIDTH` is not public.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    let p = crates_dir().join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// Production lines of `src` (comments blanked; inline `#[cfg(test)] mod`
/// bodies blanked), line-aligned.
fn production_lines(src: &str) -> Vec<String> {
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let mut prod: Vec<String> = lexed
        .without_comments()
        .split('\n')
        .map(str::to_owned)
        .collect();
    let code: Vec<String> = lexed.code().split('\n').map(str::to_owned).collect();
    let mut i = 0;
    while i < code.len() {
        let attr = code[i].trim_start().starts_with("#[cfg(test)]");
        let opens_mod = |l: &str| {
            let t = l
                .trim_start()
                .trim_start_matches("#[cfg(test)]")
                .trim_start();
            (t.starts_with("mod ") || t.starts_with("pub mod ") || t.starts_with("pub(crate) mod "))
                && (t.contains('{') || t.ends_with(';'))
        };
        if attr && (opens_mod(&code[i]) || code.get(i + 1).is_some_and(|n| opens_mod(n))) {
            let (mut depth, mut opened, mut j) = (0i32, false, i);
            while j < code.len() {
                for c in code[j].chars() {
                    if c == '{' {
                        depth += 1;
                        opened = true;
                    } else if c == '}' {
                        depth -= 1;
                    }
                }
                let ends_decl = !opened && code[j].trim_end().ends_with(';') && j > i;
                prod[j].clear();
                if (opened && depth <= 0) || ends_decl {
                    break;
                }
                j += 1;
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    prod
}

/// Production `.rs` files under `crates/<krate>/src` (relative to `crates/`),
/// excluding the files the compiler's module graph reaches only under
/// `cfg(test)` (`xtask::feature_test_inventory`).
fn production_files(krate: &str) -> Vec<String> {
    let root = crates_dir();
    let workspace = xtask::walk::workspace_root(&root).expect("workspace root");
    let src_dir = root.join(krate).join("src");
    let test_only: std::collections::BTreeSet<PathBuf> =
        xtask::feature_test_inventory::test_only_module_sources(
            &workspace,
            &src_dir.join("lib.rs"),
        )
        .expect("compiler module graph")
        .into_iter()
        .collect();
    let mut files = Vec::new();
    xtask::walk::collect_rs_files(&src_dir, &mut files).expect("collect sources");
    files.sort();
    files
        .into_iter()
        .filter(|f| !test_only.contains(&f.canonicalize().expect("canonical source")))
        .map(|f| {
            f.strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

/// `(1-based line, body)` of the first `fn <name>(` in `rel` (production view).
fn fn_body(rel: &str, name: &str) -> Option<(usize, String)> {
    let lines = production_lines(&read(rel));
    let at = lines
        .iter()
        .position(|l| l.contains(&format!("fn {name}(")))?;
    let (mut depth, mut opened) = (0i32, false);
    let mut body = String::new();
    for l in &lines[at..] {
        body.push_str(l);
        body.push('\n');
        for c in l.chars() {
            if c == '{' {
                depth += 1;
                opened = true;
            } else if c == '}' {
                depth -= 1;
            }
        }
        if opened && depth <= 0 {
            break;
        }
    }
    Some((at + 1, body))
}

#[test]
fn scanners_see_their_patterns_on_inline_fixtures() {
    let fixture = "fn keep() { let _ = TABLE_BORDER; }\n// TABLE_BORDER in a comment\n#[cfg(test)]\nmod tests {\n    fn t() { let _ = TABLE_BORDER; }\n}\n";
    let prod = production_lines(fixture);
    let hits: Vec<usize> = prod
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains("TABLE_BORDER"))
        .map(|(i, _)| i + 1)
        .collect();
    assert_eq!(
        hits,
        [1],
        "the production reader is seen; the comment and the cfg(test) module are not"
    );
}

// ─── Chords: the formatting table decodes Exact ─────────────────────────────

fn formatting_chord_delegates_exactly(host: &str, shared: &str) -> bool {
    use syn::visit::Visit;
    #[derive(Default)]
    struct Calls {
        delegates: bool,
        exact: bool,
        command_guard: bool,
    }
    impl<'ast> Visit<'ast> for Calls {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(path) = call.func.as_ref() {
                let segments: Vec<_> = path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                self.delegates |= segments == ["crate", "editor", "input", "formatting"];
            }
            syn::visit::visit_expr_call(self, call);
        }
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            self.command_guard |= call.method == "command";
            if call.method == "matches" && call.args.len() == 4 {
                self.exact |= matches!(call.args.last(), Some(syn::Expr::Path(path))
                    if path.path.segments.iter().map(|s|s.ident.to_string()).collect::<Vec<_>>() == ["ModifierMatch", "Exact"]);
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let host = syn::parse_file(host).expect("host source");
    let shared = syn::parse_file(shared).expect("shared source");
    let mut edge = Calls::default();
    for item in &host.items {
        let syn::Item::Impl(implementation) = item else {
            continue;
        };
        if !matches!(implementation.self_ty.as_ref(), syn::Type::Path(path) if path.path.segments.last().is_some_and(|s|s.ident == "RichDocAreaHandle"))
        {
            continue;
        }
        for item in &implementation.items {
            if let syn::ImplItem::Fn(method) = item {
                if method.sig.ident == "apply_formatting_key" {
                    edge.visit_block(&method.block);
                }
            }
        }
    }
    let mut decoder = Calls::default();
    for item in &shared.items {
        if let syn::Item::Fn(function) = item {
            if function.sig.ident == "formatting" {
                decoder.visit_block(&function.block);
            }
        }
    }
    edge.delegates && !edge.command_guard && decoder.exact && !decoder.command_guard
}

#[test]
fn formatting_chord_owner_detector_rejects_unwired_or_inexact_decoders() {
    let host = "impl RichDocAreaHandle { fn apply_formatting_key() { crate::editor::input::formatting(key, modifiers); } }";
    let shared =
        "fn formatting() { shortcut.matches(key, modifiers, platform, ModifierMatch::Exact); }";
    assert!(formatting_chord_delegates_exactly(host, shared));
    for wrong_host in [
        "impl Other { fn apply_formatting_key() { crate::editor::input::formatting(key, modifiers); } }",
        "impl RichDocAreaHandle { fn other() { crate::editor::input::formatting(key, modifiers); } }",
        "impl RichDocAreaHandle { fn apply_formatting_key() { /* crate::editor::input::formatting(key, modifiers); */ } }",
        "impl RichDocAreaHandle { fn apply_formatting_key() { let _ = \"crate::editor::input::formatting(key, modifiers)\"; } }",
        "impl RichDocAreaHandle { fn apply_formatting_key() { other::formatting(key, modifiers); } }",
        "impl RichDocAreaHandle { fn apply_formatting_key() { if modifiers.command() { crate::editor::input::formatting(key, modifiers); } } }",
    ] { assert!(!formatting_chord_delegates_exactly(wrong_host, shared)); }
    for wrong_shared in [
        "fn other() { shortcut.matches(key, modifiers, platform, ModifierMatch::Exact); }",
        "fn formatting() { shortcut.matches(key, modifiers, platform, ModifierMatch::Superset); }",
        "fn formatting() { let _ = \"ModifierMatch::Exact\"; }",
        "fn formatting() { /* shortcut.matches(key, modifiers, platform, ModifierMatch::Exact); */ }",
        "fn formatting() { if modifiers.command() { shortcut.matches(key, modifiers, platform, ModifierMatch::Exact); } }",
    ] { assert!(!formatting_chord_delegates_exactly(host, wrong_shared)); }
}

#[test]
fn rda_formatting_chords_decode_through_the_exact_match() {
    assert!(formatting_chord_delegates_exactly(
        &read("openapp-widgets/src/rich_doc_area/handle.rs"),
        &read("openapp-widgets/src/editor/input.rs")),
        "RichDocArea's formatting method must call the shared decoder, whose actual matches call uses ModifierMatch::Exact without a command() guard");
}

// ─── Holds: text drags hold the I-beam ──────────────────────────────────────

// A text drag keeps the I-beam for the whole drag (native macOS).
#[test]
fn rda_text_drags_hold_the_ibeam() {
    let rel = "openapp-widgets/src/rich_doc_area/gestures.rs";
    let (line, body) = fn_body(rel, "hold_pointer_gesture").expect("RichDocArea's gesture hold");
    assert!(
        !body.contains("ctx.hold_pointer_gesture()") && body.contains("hold_cursor_until_release"),
        "heat 3 follow-up — {rel}:{line}: RichDocArea's text drags (Selection / CellText / RegionText) hold the \
         I-beam until release (`hold_cursor_until_release`), never the cursorless hold:\n{body}"
    );
}

// ─── U5-19: the table grid line is a HairlineStyle part ─────────────────────

#[test]
fn the_table_grid_line_is_a_hairline_part_with_one_resolved_width() {
    let mut found = Vec::new();
    for krate in ["openapp-text", "openapp-widgets", "openapp"] {
        for rel in production_files(krate) {
            for (n, line) in production_lines(&read(&rel)).iter().enumerate() {
                if line
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .any(|w| w == "TABLE_BORDER")
                {
                    found.push(format!("{rel}:{} — reads `TABLE_BORDER` (the grid line's width is a part, resolved once)", n + 1));
                }
            }
        }
    }
    let rda = production_files("openapp-widgets")
        .into_iter()
        .filter(|r| r.contains("rich_doc_area"))
        .any(|rel| {
            production_lines(&read(&rel))
                .iter()
                .any(|l| l.contains("pub fn table_rule_style(") && l.contains("HairlineStyle"))
        });
    if !rda {
        found.push("openapp-widgets/src/rich_doc_area — no `pub fn table_rule_style(.., HairlineStyle)` part".to_string());
    }
    assert!(
        found.is_empty(),
        "hunt U5-19 — {} finding(s); the table grid line is a `HairlineStyle` part and the stroke, the row stride, \
         pagination and hit-testing read ONE resolved width:\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

// ─── U5-20: a typed table sizing mode ────────────────────────────────────────

#[test]
fn document_tables_have_a_typed_sizing_mode_and_no_public_seed_constant() {
    let rel = "openapp-text/src/rich_doc.rs";
    let lines = production_lines(&read(rel));
    let mut found = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        if t.starts_with("pub const TABLE_COL_DEFAULT_WIDTH") {
            found.push(format!("{rel}:{} — `TABLE_COL_DEFAULT_WIDTH` is public (a seed every uniform table lays out identically under)", n + 1));
        }
        if t.starts_with("width: Option<f32>,") {
            found.push(format!(
                "{rel}:{} — `DocTable` keeps G86's implicit two-way mode `width: Option<f32>`",
                n + 1
            ));
        }
    }
    let at = lines
        .iter()
        .position(|l| l.trim_start().starts_with("pub enum TableSizing"));
    match at {
        None => found.push(format!(
            "{rel} — no `pub enum TableSizing` (fill / fixed px / fit content)"
        )),
        Some(at) => {
            let attrs: Vec<&str> = lines[..at]
                .iter()
                .rev()
                .map(|l| l.trim())
                .take_while(|l| l.is_empty() || l.starts_with("#["))
                .collect();
            if attrs.iter().any(|a| a.contains("non_exhaustive")) {
                found.push(format!("{rel}:{} — `TableSizing` is `#[non_exhaustive]` (policy P1: an enum the app reads back is exhaustive)", at + 1));
            }
        }
    }
    let lib = "openapp-text/src/lib.rs";
    for (n, line) in production_lines(&read(lib)).iter().enumerate() {
        if line
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|w| w == "TABLE_COL_DEFAULT_WIDTH")
        {
            found.push(format!(
                "{lib}:{} — re-exports `TABLE_COL_DEFAULT_WIDTH`",
                n + 1
            ));
        }
    }
    assert!(
        found.is_empty(),
        "hunt U5-20 — {} finding(s):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}
