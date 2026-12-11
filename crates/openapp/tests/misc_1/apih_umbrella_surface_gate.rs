//! CARD-7 — Umbrella surface completeness gate (mechanical recurrence guard).
//!
//! Diffs the `openapp-widgets` CRATE-ROOT public *type* surface against the
//! `openapp` umbrella so the NEXT catalog widget that lands a crate-root
//! `pub use` but forgets its umbrella re-export FAILS THIS TEST rather than
//! shipping an unreachable API (the exact class of the seven CARD-7 bugs).
//!
//! This is a source-scan LINT, deliberately distinct from the band-aid-immune
//! compile-time reachability witness in `seam_umbrella_reachability_model_view.rs`
//! (which is the primary proof for the seven bugs). There is no runtime behaviour
//! for "did a maintainer add a re-export", so a completeness gate is inherently a
//! source-surface check — but it stays honest by parsing the *structured*
//! `pub use` surface (not asserting a hand-picked literal string) and by
//! excluding only principled categories: `#[doc(hidden)]` re-exports (not part of
//! the public catalog), `__test-support`-gated re-exports (never shipped) and an
//! allowlist of public-but-intentionally-not-umbrella'd types whose premise
//! ("the widgets root exports it AND the umbrella omits it") is itself checked.
//!
//! RED at HEAD: the seven CARD-7 types are absent from the umbrella. GREEN once
//! the re-exports land.

use std::collections::BTreeSet;
use std::fs;

/// Public types the `openapp-widgets` crate root exports on purpose but that are
/// deliberately NOT surfaced through the umbrella catalog. Each needs a reason,
/// and each is checked both ways: still a widgets-root export AND absent from
/// the umbrella.
///
/// - `ScopedTheme`: the resolved theme a `with_theme` scope carries — the
///   scope's internal mechanism. No public API takes or returns it, so an app
///   has nothing to name it for.
const UMBRELLA_OMIT_ALLOWLIST: &[&str] = &["ScopedTheme"];

fn crate_root(rel: &str) -> String {
    let manifest = env!("CARGO_MANIFEST_DIR"); // .../crates/openapp
    fs::read_to_string(format!("{manifest}/{rel}"))
        .unwrap_or_else(|e| panic!("cannot read {rel}: {e}"))
}

/// Strip `//`-and-`///`-and-`//!` line comments so a doc-comment mentioning a
/// type name (or a `https://` URL) can never false-match. We drop everything
/// from the first `//` on each line — `pub use` statements never carry a mid-
/// statement `//` except a trailing comment, which is exactly what we want gone.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Extract the set of *type-like* identifiers re-exported at a crate root via
/// `pub use PATH::{ ... };` / `pub use PATH::Name;`, skipping any whose statement
/// is preceded by a `#[doc(hidden)]` or a `__test-support`-only `#[cfg]` attribute. Type-like = starts uppercase,
/// contains a lowercase letter, and is not an ALL_CAPS const.
fn crate_root_pub_use_types(raw: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let lexed = xtask::walk::lex(raw).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();

    let mut pending_doc_hidden = false;
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim();

        if trimmed.starts_with("#[doc(hidden)]")
            || trimmed.starts_with("#[cfg(any(test, feature = \"__test-support\"))]")
        {
            pending_doc_hidden = true;
            i += 1;
            continue;
        }

        // A `pub use` at the START of a (trimmed) line begins a statement that
        // may span several lines until the terminating `;`.
        if trimmed.starts_with("pub use ") {
            let doc_hidden = pending_doc_hidden;
            pending_doc_hidden = false;

            let mut stmt = String::new();
            loop {
                stmt.push_str(lines[i]);
                stmt.push(' ');
                if lines[i].contains(';') {
                    break;
                }
                i += 1;
                if i >= lines.len() {
                    break;
                }
            }

            if !doc_hidden {
                collect_names_from_stmt(&stmt, &mut out);
            }
            i += 1;
            continue;
        }

        // Any other non-blank, non-attribute line clears a dangling doc-hidden.
        if !trimmed.is_empty() && !trimmed.starts_with("#[") {
            pending_doc_hidden = false;
        }
        i += 1;
    }
    out
}

fn collect_names_from_stmt(stmt: &str, out: &mut BTreeSet<String>) {
    let mut push = |name: &str| {
        let name = name.trim();
        // Handle `X as Y` — the source symbol is the canonical name.
        let name = name.split(" as ").next().unwrap_or(name).trim();
        if is_type_like(name) {
            out.insert(name.to_string());
        }
    };

    // Braced group: `::{ A, B, C }`.
    if let (Some(lb), Some(rb)) = (stmt.find('{'), stmt.rfind('}')) {
        if lb < rb {
            for part in stmt[lb + 1..rb].split(',') {
                push(part);
            }
            return;
        }
    }
    // Single: `::Name;` — take the last path segment before `;`.
    if let Some(semi) = stmt.find(';') {
        if let Some(seg) = stmt[..semi].rsplit("::").next() {
            push(seg);
        }
    }
}

fn is_type_like(name: &str) -> bool {
    let mut chars = name.chars();
    let first = match chars.next() {
        Some(c) => c,
        None => return false,
    };
    if !first.is_ascii_uppercase() {
        return false;
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return false; // paths, generics, stray tokens
    }
    // Must contain a lowercase letter → excludes ALL_CAPS consts (WIDGET_CATALOG_*).
    name.chars().any(|c| c.is_ascii_lowercase())
}

#[test]
fn every_widgets_root_type_is_reachable_through_the_umbrella() {
    let widgets_root = strip_line_comments(&crate_root("../openapp-widgets/src/lib.rs"));
    let umbrella_src = strip_line_comments(&crate_root("src/lib.rs"));

    let widget_types = crate_root_pub_use_types(&crate_root("../openapp-widgets/src/lib.rs"));

    // Sanity: the parser actually found the surface (guards against a silent
    // parser breakage that would false-GREEN the whole gate).
    assert!(
        widget_types.len() > 100,
        "surface parser regressed — only {} type-like names extracted from the \
         openapp-widgets crate root (expected >100)",
        widget_types.len()
    );

    let allow: BTreeSet<&str> = UMBRELLA_OMIT_ALLOWLIST.iter().copied().collect();

    let mut missing: Vec<String> = Vec::new();
    for name in &widget_types {
        if allow.contains(name.as_str()) {
            continue;
        }
        // Word-boundary presence: `\bName\b` where the umbrella names it.
        if !contains_word(&umbrella_src, name) {
            missing.push(name.clone());
        }
    }

    // Belt-and-braces: every allowlisted name must still be a REAL widgets-root
    // export (so a stale allowlist entry is caught rather than masking a gap) AND
    // genuinely absent from the umbrella (so a false "omitted" premise is RED).
    for a in &allow {
        assert!(
            widget_types.contains(*a),
            "allowlist entry `{a}` is no longer an openapp-widgets crate-root type — \
             remove it from UMBRELLA_OMIT_ALLOWLIST",
        );
        assert!(
            !contains_word(&umbrella_src, a),
            "allowlist entry `{a}` claims the umbrella omits it, but the umbrella names \
             it — the premise is false; remove the entry",
        );
    }

    assert!(
        missing.is_empty(),
        "these openapp-widgets crate-root public types are NOT reachable through the \
         `openapp` umbrella (add an explicit `pub use openapp_widgets::{{…}}` re-export, \
         or, if intentionally internal, allowlist with a reason):\n  {}",
        missing.join("\n  ")
    );

    // Silence unused-in-some-configs warning for the stripped widgets copy.
    let _ = widgets_root.len();
}

/// True if `name` appears in `hay` delimited by non-identifier chars.
fn contains_word(hay: &str, name: &str) -> bool {
    let bytes = hay.as_bytes();
    let nb = name.as_bytes();
    if nb.is_empty() {
        return false;
    }
    let mut start = 0usize;
    while let Some(pos) = hay[start..].find(name) {
        let idx = start + pos;
        let before_ok = idx == 0 || !is_ident_byte(bytes[idx - 1]);
        let after = idx + nb.len();
        let after_ok = after >= bytes.len() || !is_ident_byte(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
