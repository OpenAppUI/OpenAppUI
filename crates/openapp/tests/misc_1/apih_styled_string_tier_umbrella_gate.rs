//! K1 — Styled-string tier umbrella-export gate (source-presence diagnostic).
//!
//! `openapp-text` exports the whole styled-string / styled-run tier at its own
//! crate root (`styled_model.rs`, `styled_string.rs`, `rich_doc.rs`), but the
//! `openapp` umbrella re-exports only a subset of it. A document app building a
//! `Document <-> RichDocModel` converter reaches for eight of these by name —
//! `StyledString`, `StyledTextModel`, `BoundaryInsertionStyle`,
//! `DynStyledTextModel`, `SpanValue`, `CellCaret`, `StyledParagraphCell`,
//! `DocTable` — and, umbrella-only, cannot: the styled read-back / write /
//! table-cell path was unreachable (the widget's own cell edit at
//! `rich_doc_area.rs` funnels `grid().cell -> cell.text.replace_styled ->
//! grid().set_cell`, but a consumer had no umbrella `StyledTextModel` to name
//! `replace_styled`, nor a `StyledParagraphCell` / `DocTable` to reach the cell).
//!
//! This is a SOURCE-scan gate — the AP#15 source-presence idiom. There is no
//! runtime behaviour for "did a maintainer add a re-export", so the honest
//! proof reads the umbrella crate root as text, extracts the set of names
//! re-exported from `openapp_text`, and asserts each of the eight is present.
//! It ALWAYS COMPILES (it never names the absent symbols), so it fails RED by
//! ASSERTION at HEAD and greens once the re-exports land. The sibling
//! `seam_styled_string_tier_umbrella.rs` is the band-aid-immune behavioural
//! proof that the re-exports actually resolve and round-trip.

use std::collections::BTreeSet;
use std::fs;

/// The eight styled-string-tier symbols a document-converter consumer names
/// umbrella-only. Each must be re-exported from `openapp_text` at the umbrella
/// crate root.
const REQUIRED_STYLED_TIER: &[&str] = &[
    "StyledString",
    "StyledTextModel",
    "BoundaryInsertionStyle",
    "DynStyledTextModel",
    "SpanValue",
    "CellCaret",
    "StyledParagraphCell",
    "DocTable",
];

fn umbrella_src() -> String {
    let manifest = env!("CARGO_MANIFEST_DIR"); // .../crates/openapp
    fs::read_to_string(format!("{manifest}/src/lib.rs"))
        .unwrap_or_else(|e| panic!("cannot read src/lib.rs: {e}"))
}

/// Drop everything from the first `//` on each line so a doc-comment (or a
/// `https://` URL) mentioning a symbol name can never false-match. A `pub use`
/// statement never carries a mid-statement `//` except a trailing comment,
/// which is exactly what we want gone.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The set of names re-exported at the umbrella crate root specifically via
/// `pub use openapp_text::{ ... };` / `pub use openapp_text::Name;` — parsed
/// structurally (not asserted as a hand-picked literal), so the gate proves a
/// real `openapp_text` re-export rather than an incidental mention.
fn openapp_text_reexported_names(raw: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let lines: Vec<&str> = raw.lines().collect();

    let mut i = 0usize;
    while i < lines.len() {
        if lines[i].trim_start().starts_with("pub use openapp_text::") {
            // Accumulate the (comment-stripped) statement until its `;`.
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
            collect_names_from_stmt(&stmt, &mut out);
        }
        i += 1;
    }
    out
}

fn collect_names_from_stmt(stmt: &str, out: &mut BTreeSet<String>) {
    let mut push = |name: &str| {
        // `X as Y` — the canonical source symbol is the pre-`as` name.
        let name = name.split(" as ").next().unwrap_or(name).trim();
        // Take the final path segment (`rich_doc::DocTable` -> `DocTable`).
        let name = name.rsplit("::").next().unwrap_or(name).trim();
        if is_type_like(name) {
            out.insert(name.to_string());
        }
    };

    if let (Some(lb), Some(rb)) = (stmt.find('{'), stmt.rfind('}')) {
        if lb < rb {
            for part in stmt[lb + 1..rb].split(',') {
                push(part);
            }
            return;
        }
    }
    // Single-symbol form: `pub use openapp_text::Name;`.
    if let Some(semi) = stmt.find(';') {
        // Strip the leading `pub use openapp_text::` before taking the segment.
        let head = &stmt[..semi];
        if let Some(seg) = head.rsplit("::").next() {
            push(seg);
        }
    }
}

/// Type-like = starts uppercase, all `[A-Za-z0-9_]`, contains a lowercase
/// letter (excludes ALL_CAPS consts like `OBJECT_REPLACEMENT`).
fn is_type_like(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_uppercase() => {}
        _ => return false,
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return false;
    }
    name.chars().any(|c| c.is_ascii_lowercase())
}

#[test]
fn umbrella_reexports_the_full_styled_string_tier() {
    let src = strip_line_comments(&umbrella_src());
    let reexported = openapp_text_reexported_names(&src);

    // Sanity: the parser actually found the openapp_text surface (guards a
    // silent parser breakage that would false-GREEN the gate). The RichDocArea
    // block alone (RichDocModel, RichStyle, DocParagraph, …) far exceeds this.
    assert!(
        reexported.len() > 10,
        "parser regressed — only {} openapp_text re-exported names found at the \
         umbrella crate root (expected many)",
        reexported.len()
    );

    let missing: Vec<&str> = REQUIRED_STYLED_TIER
        .iter()
        .copied()
        .filter(|n| !reexported.contains(*n))
        .collect();

    assert!(
        missing.is_empty(),
        "these styled-string-tier symbols are NOT re-exported from `openapp_text` at \
         the `openapp` umbrella crate root (add `pub use openapp_text::{{…}}` for each):\n  {}",
        missing.join("\n  ")
    );
}
