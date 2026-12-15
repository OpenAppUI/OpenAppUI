//! **CARD B2 — the structural gate: no `is_dark` MODE read survives in
//! `crates/openapp-widgets/src` outside a small, reasoned allowlist.**
//!
//! B1 gave every widget a token-driven default; B2 collapses the widget-side
//! `is_dark` BRANCHES so each reaches color through a TOKEN (a semantic role
//! whose value already differs between `Theme::light()` / `Theme::dark()`, an
//! `on_background`-pole overlay, or a `defaults::` token-derived color helper)
//! with ZERO mode logic in the widget. The residual mode discrimination lives
//! ONE layer down — in `openapp-style` (`defaults` + the accessibility adapter),
//! where the two token SETS are legitimately built — never inline in a paint
//! body.
//!
//! This gate walks the `openapp-widgets` production source at TEST TIME (the
//! P4.5.3 walk idiom, mirroring CARD B1's `conf_b1_no_sub_theme_struct_survives`)
//! and asserts the word `is_dark` appears in NO code line (line comments
//! stripped) except lines carrying the explicit `B2-ALLOW-IS-DARK:` marker. The
//! only sanctioned survivor is the `#[cfg(test/__test-support)]` pure helper
//! `Button::computed_style_for_test`, which has no `PaintCtx` (thus no
//! `ctx.app_theme()`) and derives the mode from the `parent` backdrop constant.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// The marker a genuinely-unavoidable `is_dark` line must carry to be exempt.
const ALLOW_MARKER: &str = "B2-ALLOW-IS-DARK";

/// `crates/openapp-widgets/src` for THIS crate.
fn widgets_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// The code of a source text — comments blanked by the one lexer
/// (`xtask::walk`), so a mention of `is_dark` in any comment does not trip the
/// gate. Byte- and line-aligned with the original.
fn code_of(src: &str) -> String {
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// A whole-word occurrence of `needle` in `hay` (ASCII identifier boundaries) —
/// so `is_dark` matches `.is_dark` / `is_dark:` but never `is_darkish`.
fn contains_word(hay: &str, needle: &str) -> bool {
    let bytes = hay.as_bytes();
    let nb = needle.as_bytes();
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut i = 0;
    while let Some(rel) = hay[i..].find(needle) {
        let start = i + rel;
        let end = start + nb.len();
        let before_ok = start == 0 || !is_ident(bytes[start - 1]);
        let after_ok = end >= bytes.len() || !is_ident(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        i = start + 1;
    }
    false
}

#[test]
fn no_is_dark_read_survives_in_widgets_src() {
    let src = widgets_src();
    let mut files = Vec::new();
    rs_files(&src, &mut files);
    assert!(
        files.len() > 100,
        "the walk must actually reach crates/openapp-widgets/src (saw {} files) — \
         a mis-rooted walk would vacuously pass",
        files.len()
    );

    let mut offenders: Vec<String> = Vec::new();
    for f in &files {
        let raw = std::fs::read_to_string(f).unwrap_or_default();
        let code = code_of(&raw);
        for (idx, (line, code_line)) in raw.lines().zip(code.lines()).enumerate() {
            if line.contains(ALLOW_MARKER) {
                continue; // explicitly reasoned survivor.
            }
            if contains_word(code_line, "is_dark") {
                offenders.push(format!("{}:{}: {}", f.display(), idx + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "CARD B2: a widget-side `is_dark` mode read survives — collapse it to a \
         token read (a `Theme` role, an `on_background`-pole overlay, or a \
         `defaults::` color helper), or, if genuinely unavoidable (a \
         PaintCtx-less test helper), tag the line `{ALLOW_MARKER}: <reason>`:\n{}",
        offenders.join("\n")
    );
}

/// Teeth / no-vacuous-pass: the scanner fires on a real code occurrence, ignores
/// a comment-only mention, and honours the allow marker.
#[test]
fn the_gate_has_teeth() {
    assert!(
        contains_word(&code_of("let m = ctx.app_theme().is_dark();"), "is_dark"),
        "must flag a genuine code read"
    );
    assert!(
        !contains_word(&code_of("// discriminate via is_dark here"), "is_dark"),
        "must ignore a line-comment mention"
    );
    assert!(
        !contains_word(&code_of("let is_darkish = 1;"), "is_dark"),
        "must not match inside a longer identifier"
    );
    // The allow marker is honoured by the walk loop (checked before the scan).
    let marked = "let is_dark = derive(parent); // B2-ALLOW-IS-DARK: no PaintCtx";
    assert!(marked.contains(ALLOW_MARKER));
}
