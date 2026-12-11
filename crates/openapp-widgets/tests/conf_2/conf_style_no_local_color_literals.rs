//! ===========================================================================
//! **Style-consistency sniffer #3 — the LOCAL COLOR-LITERAL GUARD (AP#11).**
//! ===========================================================================
//!
//! `docs/WIDGETS.md` "Convention — Styling" gives every color exactly one of
//! three homes: a `Theme` token, an `openapp_style::defaults` projection of the
//! tokens, or (for a mode-selected constant) `openapp_style::palette`. A color
//! LITERAL inside `crates/openapp-widgets/src` — `Color::rgb(0x2E, 0x7D, 0x32)`,
//! `Color::from_rgba_u32(0xCCCC_CCFF)`, `Color::from_hex("#…")` with literal
//! arguments — is a fourth home: a per-widget palette fork that no theme,
//! `with_theme` scope, or accessibility adaptation can reach.
//!
//! This is the AP#11-style static guard for that class (the shape of
//! `guard_arena_sole_owner_no_inline_paint`): a comment-blind, test-module-blind
//! scan of every widget source file for a color constructor whose EVERY
//! argument is a numeric or string literal. Derived constructions —
//! `Color::rgba(fg.r(), fg.g(), fg.b(), 0x40)` — have a non-literal argument
//! and are NOT flagged (they track a token). Every finding is a failure line
//! naming `file:line` and the literal; there is no allow-list beyond the
//! in-source `PALETTE-EXEMPT:` marker.
//!
//! # Discriminator controls
//!
//! `detector_flags_literal_ctors_and_ignores_derived_ones` feeds the detector
//! real source shapes: literal `rgb` / `rgba` / `from_rgba_u32` / `from_hex`
//! are flagged; the token-derived `rgba(fg.r(), …)`, a mention inside a `//`
//! comment, and a literal inside the `#[cfg(test)] mod tests` tail are not.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use crate::style_support::scan::{all_source_files, production_lines, widgets_src};

const CTORS: &[&str] = &[
    "Color::rgb(",
    "Color::rgba(",
    "Color::from_rgba_u32(",
    "Color::from_hex(",
];

/// `true` iff `arg` is a numeric literal (`12`, `0xFF`, `0xCCCC_CCFF`, `255u8`)
/// or a string literal (`"#FF0000"`).
fn is_literal_arg(arg: &str) -> bool {
    let a = arg.trim();
    if a.is_empty() {
        return false;
    }
    if a.starts_with('"') && a.ends_with('"') && a.len() >= 2 {
        return true;
    }
    let body = a
        .strip_prefix("0x")
        .or_else(|| a.strip_prefix("0X"))
        .unwrap_or(a);
    let body = body.trim_end_matches("u8").trim_end_matches("u32");
    !body.is_empty() && body.chars().all(|c| c.is_ascii_hexdigit() || c == '_')
}

/// The canonical rendering of one literal construction, e.g.
/// `Color::rgb(0x2E,0x7D,0x32)` (whitespace removed) — the ledger key.
fn canonical(ctor: &str, args: &[&str]) -> String {
    let joined = args
        .iter()
        .map(|a| a.trim().to_string())
        .collect::<Vec<_>>()
        .join(",");
    format!("{ctor}{joined})")
}

/// Every literal color construction in one line of production code.
fn literal_ctors_in_line(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for ctor in CTORS {
        let mut search = code;
        while let Some(idx) = search.find(ctor) {
            let after = &search[idx + ctor.len()..];
            // Take the argument list up to the matching `)`.
            let mut depth = 1usize;
            let mut end = None;
            for (i, ch) in after.char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(i);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(end) = end else { break };
            let args: Vec<&str> = after[..end].split(',').collect();
            if !args.is_empty() && args.iter().all(|a| is_literal_arg(a)) {
                out.push(canonical(ctor, &args));
            }
            search = &after[end..];
        }
    }
    out
}

/// The house exemption marker: a literal is a sanctioned non-theme color
/// (measurement-only shaping ink, a color-space pole, …) when `PALETTE-EXEMPT:`
/// appears on its own line or anywhere above it within the same paragraph —
/// the contiguous run of non-blank lines the marker comment opens.
const EXEMPT_MARKER: &str = "PALETTE-EXEMPT";

fn is_exempt(raw_lines: &[&str], line_number: usize) -> bool {
    let mut i = line_number - 1;
    loop {
        let Some(line) = raw_lines.get(i) else {
            return false;
        };
        if line.trim().is_empty() {
            return false;
        }
        if line.contains(EXEMPT_MARKER) {
            return true;
        }
        if i == 0 {
            return false;
        }
        i -= 1;
    }
}

/// file → set of `line: canonical` findings (exempt-marked literals skipped).
fn scan_tree() -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for rel in all_source_files() {
        let text = fs::read_to_string(widgets_src().join(&rel)).unwrap();
        let raw: Vec<&str> = text.lines().collect();
        for (ln, code) in production_lines(&text) {
            if is_exempt(&raw, ln) {
                continue;
            }
            for lit in literal_ctors_in_line(&code) {
                out.entry(rel.clone())
                    .or_default()
                    .insert(format!("{ln}: {lit}"));
            }
        }
    }
    out
}

#[test]
fn no_local_color_literal_in_widget_production_code() {
    let observed = scan_tree();
    let offenders: Vec<String> = observed
        .iter()
        .flat_map(|(file, findings)| findings.iter().map(move |f| format!("{file}:{f}")))
        .collect();
    assert!(
        offenders.is_empty(),
        "{} literal color construction(s) in openapp-widgets production code \
         (comment-blind, `#[cfg(test)]` modules and `PALETTE-EXEMPT:` paragraphs \
         excluded). A color has three homes — a `Theme` token, an \
         `openapp_style::defaults` projection of the tokens, or an \
         `openapp_style::palette` constant; a literal here is a per-widget \
         palette fork no theme, `with_theme` scope, or accessibility adaptation \
         can reach. Move each one:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator control: real source shapes in, exact verdicts out.
#[test]
fn detector_flags_literal_ctors_and_ignores_derived_ones() {
    let fixture = r##"
const FALLBACK_BORDER_COLOR: Color = Color::from_rgba_u32(0xCCCC_CCFF);
let a = Color::rgb(0xFF, 0x3B, 0x30);
let b = Color::rgba(0x80, 0x80, 0x80, 64);
let c = Color::from_hex("#112233").unwrap();
let derived = Color::rgba(fg.r(), fg.g(), fg.b(), 0x40); // token-derived: NOT flagged
let mixed = Color::rgb(r, 0, 0);
// Color::rgb(1, 2, 3) — a comment, NOT flagged
let s = "Color::rgb(9, 9, 9)"; /* a string literal, still literal args — flagged by design */
// PALETTE-EXEMPT: measurement-only shaping color (two-line marker,
// covers the whole paragraph below it).
let exempt_a = Color::rgba(0, 0, 0, 0xFF);
let exempt_b = Color::rgba(0xFF, 0xFF, 0xFF, 0xFF);

let not_exempt = Color::rgb(4, 4, 4); // a blank line ended the marked paragraph
#[cfg(test)]
mod tests {
    const T: Color = Color::rgb(7, 7, 7);
}
"##;
    let raw: Vec<&str> = fixture.lines().collect();
    let mut found = Vec::new();
    for (ln, code) in production_lines(fixture) {
        if is_exempt(&raw, ln) {
            continue;
        }
        found.extend(literal_ctors_in_line(&code));
    }
    assert_eq!(
        found,
        vec![
            "Color::from_rgba_u32(0xCCCC_CCFF)".to_string(),
            "Color::rgb(0xFF,0x3B,0x30)".to_string(),
            "Color::rgba(0x80,0x80,0x80,64)".to_string(),
            "Color::from_hex(\"#112233\")".to_string(),
            "Color::rgb(9,9,9)".to_string(),
            "Color::rgb(4,4,4)".to_string(),
        ]
    );
    assert!(is_literal_arg(" 0xCCCC_CCFF "));
    assert!(is_literal_arg("255u8"));
    assert!(!is_literal_arg("fg.r()"));
    assert!(!is_literal_arg("BORDER_ALPHA"));
}
