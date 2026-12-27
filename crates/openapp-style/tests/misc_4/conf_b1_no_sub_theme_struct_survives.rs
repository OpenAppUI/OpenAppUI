//! **CARD B1 — the structural gate: no per-widget-kind sub-theme STRUCT name
//! survives anywhere in `crates/*/src`.**
//!
//! The sub-theme dissolution deleted `ButtonTheme`, `ButtonThemeSet`,
//! `TextFieldTheme`, `DialogTheme`, `SliderTheme`, `MenuTheme` (structs + ctors)
//! and moved every widget's default appearance onto the token-driven
//! [`openapp_style::defaults`] packs. This gate walks the workspace source at
//! TEST TIME (the P4.5.3 walk idiom) and asserts none of those struct
//! identifiers is DEFINED (`struct X` / `impl X`) or NAMED as a type anywhere in
//! production source again — a regression that reintroduced one would trip here.
//!
//! `CodeAreaTheme` / `RichDocAreaTheme` are DELIBERATELY EXEMPT: CARD B1 keeps
//! them as the return TYPES of `defaults::code_area` / `rich_doc_area` (only
//! their storage on `Theme` died), so their names legitimately survive.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// The retired sub-theme struct identifiers that must NOT reappear in prod src.
const RETIRED: &[&str] = &[
    "ButtonThemeSet",
    "ButtonOverrides",
    // `ButtonTheme` is a substring of `ButtonThemeSet`, so it is checked with a
    // word-boundary scan below rather than a plain `contains`.
    "TextFieldTheme",
    "DialogTheme",
    "SliderTheme",
    "MenuTheme",
];

/// Workspace root = this crate's manifest dir's parent's parent
/// (`.../crates/openapp-style` → `.../`).
fn workspace_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .expect("crates/<crate> has a two-level ancestor (the workspace root)")
        .to_path_buf()
}

/// Recursively collect every `.rs` file under a `src/` dir.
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

/// Every `crates/*/src/**/*.rs` file in the workspace.
fn all_prod_sources() -> Vec<PathBuf> {
    let crates = workspace_root().join("crates");
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&crates) {
        for entry in entries.flatten() {
            let src = entry.path().join("src");
            if src.is_dir() {
                rs_files(&src, &mut out);
            }
        }
    }
    out
}

/// Strip `//` line comments so a struct name mentioned only in prose does not
/// trip the gate (block comments are left; the identifiers do not appear in any
/// surviving block comment, and a false positive there would be caught + fixed).
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// A whole-word occurrence of `needle` in `hay` (ASCII identifier boundaries).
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
fn no_retired_sub_theme_struct_name_survives_in_prod_src() {
    let files = all_prod_sources();
    assert!(
        files.len() > 50,
        "the walk must actually reach the workspace src tree (saw {} files) — a \
         mis-rooted walk would vacuously pass",
        files.len()
    );

    let mut offenders: Vec<String> = Vec::new();
    for f in &files {
        let raw = std::fs::read_to_string(f).unwrap_or_default();
        let code = strip_line_comments(&raw);
        // `ButtonTheme` as a whole word (excludes `ButtonThemeSet`).
        if contains_word(&code, "ButtonTheme") {
            offenders.push(format!("{}: ButtonTheme", f.display()));
        }
        for name in RETIRED {
            if code.contains(name) {
                offenders.push(format!("{}: {name}", f.display()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "CARD B1: a retired per-widget-kind sub-theme struct name reappeared in \
         production source (it must be a `defaults` token pack instead):\n{}",
        offenders.join("\n")
    );
}

/// Teeth / no-vacuous-pass: the scanner DOES fire on a planted occurrence, and
/// the exempt survivors (`CodeAreaTheme` / `RichDocAreaTheme`) are NOT flagged.
#[test]
fn the_gate_detects_a_planted_name_and_exempts_the_survivors() {
    assert!(
        contains_word("let x: ButtonTheme = todo!();", "ButtonTheme"),
        "the word scanner must detect a genuine ButtonTheme occurrence"
    );
    assert!(
        !contains_word("let s: ButtonThemeSet = todo!();", "ButtonTheme"),
        "the word scanner must NOT match ButtonTheme inside ButtonThemeSet"
    );
    // The survivors are not in the retired list, so a file naming them is clean.
    let survivor_src = "pub fn code_area() -> CodeAreaTheme { todo!() }\n\
                        pub fn rich_doc_area() -> RichDocAreaTheme { todo!() }";
    for name in RETIRED {
        assert!(
            !survivor_src.contains(name),
            "the surviving return types must not collide with a retired name"
        );
    }
}
