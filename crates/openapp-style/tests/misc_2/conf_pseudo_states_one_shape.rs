//! **`PseudoStates` has one shape: built through its door, never by literal**
//! (card api-leftovers-5, audit policy P6 / A26).
//!
//! `PseudoStates` stays on the umbrella — a custom widget reads its pseudo-state
//! in paint through it — but as a value type with ONE representation that a
//! future state can extend without breaking a caller: `#[non_exhaustive]`, no
//! `pub` field, built from `PseudoStates::new()` / `default()` and the
//! chainable `with_*` setters, read through the accessors. A struct literal
//! outside `openapp-style` therefore does not compile; this arm pins that from
//! source (no trybuild): the definition's shape, and that no literal survives
//! anywhere in the workspace outside the defining crate's own `src`.
//!
//! RED before api-leftovers-5: every field `pub`, no `#[non_exhaustive]`, and
//! 87 literals across 47 files outside `openapp-style/src`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            walk(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Drop `//` line comments (doc comments included) so prose naming the old
/// literal shape never reads as code.
fn code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Line numbers of every `PseudoStates { .. }` literal or pattern in `src`
/// (a struct expression, a destructuring pattern), excluding the definition.
fn literal_lines(src: &str) -> Vec<usize> {
    code(src)
        .lines()
        .enumerate()
        .filter(|(_, l)| {
            let mut rest = *l;
            while let Some(i) = rest.find("PseudoStates") {
                let before = &rest[..i];
                let after = rest[i + "PseudoStates".len()..].trim_start();
                let is_ident_end = !after.starts_with(|c: char| c.is_alphanumeric() || c == '_');
                let is_ident_start = !before.ends_with(|c: char| c.is_alphanumeric() || c == '_');
                // What precedes the (possibly path-qualified) name: a return
                // arrow, `impl` / `for` or `struct` opens a body, not a literal.
                let head = before
                    .trim_end_matches(|c: char| c.is_alphanumeric() || c == '_' || c == ':')
                    .trim_end();
                let opens_a_body = ["->", "impl", "for", "struct"]
                    .iter()
                    .any(|k| head.ends_with(k));
                if is_ident_start && is_ident_end && after.starts_with('{') && !opens_a_body {
                    return true;
                }
                rest = &rest[i + 1..];
            }
            false
        })
        .map(|(i, _)| i + 1)
        .collect()
}

/// The `{ .. }` body of `pub struct PseudoStates` and the attribute lines
/// directly above it.
fn definition(cascade: &str) -> (Vec<String>, String) {
    let at = cascade
        .find("pub struct PseudoStates")
        .expect("`pub struct PseudoStates` is declared in cascade.rs");
    // `at` is a line start, so the last line of the prefix is the one directly
    // above the declaration. Comments (docs included) are blank in the one
    // lexer's view, so the walk passes them and keeps the attributes.
    let lexed = openapp_test_source::walk::lex(cascade).expect("source-presence input must lex");
    let attrs = lexed.without_comments()[..at]
        .lines()
        .rev()
        .take_while(|l| l.trim().is_empty() || l.trim_start().starts_with("#["))
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())
        .collect();
    let body_start = at + cascade[at..].find('{').expect("struct body");
    let body_end = body_start
        + cascade[body_start..]
            .find("\n}")
            .expect("struct body closes");
    (attrs, code(&cascade[body_start..body_end]))
}

#[test]
fn pseudo_states_is_non_exhaustive_with_private_fields() {
    let cascade = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/cascade.rs"))
        .expect("read cascade.rs");
    let (attrs, body) = definition(&cascade);
    assert!(
        attrs.iter().any(|a| a == "#[non_exhaustive]"),
        "`PseudoStates` is not `#[non_exhaustive]` — a future pseudo-state would break every \
         caller that builds one. Attributes: {attrs:?}"
    );
    let public: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("pub "))
        .collect();
    assert!(
        public.is_empty(),
        "`PseudoStates` exposes {} `pub` field(s) — one representation is the accessor / \
         `with_*` door, not field access:\n  {}",
        public.len(),
        public.join("\n  ")
    );
    for door in [
        "fn new() -> Self",
        "fn hover(self) -> bool",
        "fn with_hover(",
        "fn selected(self) -> bool",
        "fn with_pressed(",
    ] {
        assert!(
            cascade.contains(door),
            "`PseudoStates` lacks its `{door}..` door"
        );
    }
}

#[test]
fn no_pseudo_states_literal_outside_openapp_style() {
    let root = workspace_root();
    let own_src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .canonicalize()
        .expect("own src");
    let mut files = Vec::new();
    for top in ["crates", "examples", "tests"] {
        walk(&root.join(top), &mut files);
    }
    files.sort();
    assert!(
        files.len() > 1000,
        "non-vacuity: the workspace walk found {} files",
        files.len()
    );
    let mut offenders = Vec::new();
    for file in &files {
        // The defining crate's own src may use its literal; this file's string
        // fixtures (the discriminator below) are not code.
        if file.canonicalize().is_ok_and(|f| f.starts_with(&own_src))
            || file.ends_with(file!().rsplit('/').next().unwrap())
        {
            continue;
        }
        let Ok(src) = fs::read_to_string(file) else {
            continue;
        };
        // A file that never spells the name has no literal to read the comments out for.
        if !src.contains("PseudoStates") {
            continue;
        }
        for line in literal_lines(&src) {
            offenders.push(format!(
                "{}:{line}",
                file.strip_prefix(&root).unwrap_or(file).display()
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} `PseudoStates {{ .. }}` literal(s) outside openapp-style — build through \
         `PseudoStates::new().with_*(..)` (or `PseudoStateRead::states()`):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator for the literal scan: struct expressions, multi-line opens and
/// patterns are found; the definition, door calls, comments and a longer
/// identifier are not.
#[test]
fn literal_scan_control() {
    let red = "let s = PseudoStates { hover: true, ..Default::default() };\n\
               let t = openapp_style::PseudoStates {\n    focus: true,\n};\n\
               let PseudoStates { hover, .. } = s;";
    assert_eq!(literal_lines(red), vec![1, 2, 5]);
    let green = "pub struct PseudoStates {\n}\n\
                 let s = PseudoStates::new().with_hover(true);\n\
                 // PseudoStates { hover: true }\n\
                 let r = PseudoStatesRead { x: 1 };\n\
                 fn f(s: PseudoStates) -> PseudoStates { s }\n\
                 fn g() -> openapp_style::PseudoStates {\n\
                 impl Default for PseudoStates {\nimpl PseudoStates {";
    assert!(
        literal_lines(green).is_empty(),
        "{:?}",
        literal_lines(green)
    );
}
