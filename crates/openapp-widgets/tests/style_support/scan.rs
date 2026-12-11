//! The production-source reader of the source-scanning style arms: every
//! `.rs` under `openapp-widgets/src`, and a file's PRODUCTION lines (comments
//! stripped, the `#[cfg(test)]` tail dropped). Moved out of
//! `conf_2::conf_style_no_local_color_literals` (w3-00) so `conf_2` and
//! `conf_3` share ONE copy.

use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn widgets_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every `.rs` under `src/`, as a path relative to `src/` with `/` separators.
pub(crate) fn all_source_files() -> Vec<String> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, base, out);
            } else if p.extension().map(|x| x == "rs").unwrap_or(false) {
                let rel = p.strip_prefix(base).unwrap();
                out.push(
                    rel.components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
    }
    let mut out = Vec::new();
    let src = widgets_src();
    walk(&src, &src, &mut out);
    // Preserve the complete disk census except files whose EVERY actual Rust
    // module path is guarded by test. Unknown/orphan/mixed-use files remain.
    static TEST_ONLY: std::sync::OnceLock<std::collections::BTreeSet<PathBuf>> =
        std::sync::OnceLock::new();
    let test_only = TEST_ONLY.get_or_init(|| {
        let root = xtask::walk::workspace_root(&src).expect("widget workspace root");
        let workspace = xtask::roster::load(&root).expect("widget audit Cargo targets");
        xtask::feature_test_inventory::test_only_workspace_sources(&workspace)
            .expect("compiler module graph")
            .into_iter()
            .collect()
    });
    out.retain(|relative| {
        !test_only.contains(&src.join(relative).canonicalize().expect("widget source"))
    });
    out
}

/// PRODUCTION code with line numbers: comments blanked by the one lexer, the
/// `#[cfg(test)] mod …` tail dropped. Returns `(line_number, code)`.
pub(crate) fn production_lines(text: &str) -> Vec<(usize, String)> {
    // Comments are blanked by the one lexer (`xtask::walk`).
    let lexed = xtask::walk::lex(text).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let mut cut = lines.len();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if t.starts_with("#[cfg(")
            && t.contains("test")
            && (1..=2).any(|k| {
                lines
                    .get(i + k)
                    .map(|n| n.trim_start().starts_with("mod "))
                    .unwrap_or(false)
            })
        {
            cut = i;
            break;
        }
    }
    lines[..cut]
        .iter()
        .enumerate()
        .map(|(i, l)| (i + 1, l.to_string()))
        .collect()
}

// ─── The top-level `impl` block reader ──────────────────────────────────────
//
// Moved out of `conf_3::conf_style_properties_are_the_same_storage` (card
// `w3-05`) so the two SAME-STORAGE arms — a `Styleable` widget's style storage,
// and a `.disabled(..)` builder's input — share ONE reader.

/// One top-level `impl` block: `(type name, trait name or empty, body)`.
pub(crate) struct ImplBlock {
    pub(crate) ty: String,
    pub(crate) trait_name: String,
    pub(crate) body: String,
}

/// Every top-level `impl` block of `src` (production lines only).
pub(crate) fn impl_blocks(src: &str) -> Vec<ImplBlock> {
    let code: Vec<String> = production_lines(src).into_iter().map(|(_, c)| c).collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < code.len() {
        let line = &code[i];
        if !line.starts_with("impl") {
            i += 1;
            continue;
        }
        // `impl<..> Trait for Type {` / `impl Type {` — the generic list
        // right after `impl` carries spaces and angle brackets of its own, so
        // it is skipped by BALANCE, not by the first space.
        let head = line.trim_end_matches('{').trim();
        let after_impl = head.strip_prefix("impl").unwrap_or(head).trim_start();
        let after_generics = strip_generics(after_impl);
        let (trait_name, ty) = match after_generics.split_once(" for ") {
            Some((t, ty)) => (t.trim().to_string(), ty.trim().to_string()),
            None => (String::new(), after_generics.trim().to_string()),
        };
        // The block's body, by brace depth from this line.
        let mut depth = 0usize;
        let mut body = String::new();
        let mut started = false;
        while i < code.len() {
            let l = &code[i];
            depth += l.matches('{').count();
            if depth > 0 {
                started = true;
            }
            depth = depth.saturating_sub(l.matches('}').count());
            body.push_str(l);
            body.push('\n');
            i += 1;
            if started && depth == 0 {
                break;
            }
        }
        let ty = type_name(&ty);
        out.push(ImplBlock {
            ty,
            trait_name: type_name(&trait_name),
            body,
        });
    }
    out
}

/// `<...>` right after `impl` (or after a trait name), skipped by BALANCE.
pub(crate) fn strip_generics(s: &str) -> String {
    let s = s.trim_start();
    if !s.starts_with('<') {
        return s.to_string();
    }
    let mut depth = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    return s[i + 1..].trim_start().to_string();
                }
            }
            _ => {}
        }
    }
    s.to_string()
}

/// The bare type name of `Trait<..>` / `Type<..> {` / `&Type`.
pub(crate) fn type_name(s: &str) -> String {
    s.trim()
        .trim_start_matches('&')
        .split('<')
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches('{')
        .trim()
        .to_string()
}

/// The body of ONE method of an impl block: from its signature up to the next
/// method, so a later `self.<field>` in a sibling method cannot be mistaken
/// for this one's answer.
pub(crate) fn method_body<'a>(block_body: &'a str, signature: &str) -> Option<&'a str> {
    let (_, rest) = block_body.split_once(signature)?;
    Some(match rest.find("\n    fn ") {
        Some(end) => &rest[..end],
        None => rest,
    })
}

/// The `self.<field>` a one-line accessor body names.
pub(crate) fn storage_field(body: &str, signature: &str) -> Option<String> {
    let method = method_body(body, signature)?;
    let (_, after) = method.split_once("self.")?;
    let field: String = after
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!field.is_empty()).then_some(field)
}
