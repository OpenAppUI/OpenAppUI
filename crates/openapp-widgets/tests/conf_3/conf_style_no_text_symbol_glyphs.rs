//! ===========================================================================
//! **No widget shapes a SYMBOL glyph as text.**
//! ===========================================================================
//!
//! Card `glyph-icons`. Chevrons, separators, check marks and close crosses
//! were drawn with `LaidOutParagraph::from_simple_string("▶", ..)` — an
//! informal style path: their ink came from neither `Styled` typography nor
//! the icon colour ladder, and they depended on the font carrying the
//! codepoint. They are template icons now (`crate::glyph_icon`).
//!
//! Source presence, comment-blind: every `from_simple_string(` call in the
//! widgets crate's production code is resolved to the string(s) its first
//! argument can take — a literal, a `const NAME: &str = ".."`, or the
//! literals of the nearest preceding `let name = ..;` / `for (name, ..) in
//! ..` binding — and a call whose strings are ALL symbol-only (no letter, no
//! digit, no whitespace) is a failure line naming `file:line` and the glyphs.
//! Text (labels, values, user-supplied glyph strings) passes.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

fn src_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read src dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Drop `//` comments (outside string literals) and `#[cfg(test)]` modules'
/// bodies are NOT dropped — a test helper shaping a symbol is still flagged.
fn strip_line_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        let mut in_str = false;
        let mut prev = ' ';
        let mut cut = line.len();
        for (i, c) in line.char_indices() {
            if c == '"' && prev != '\\' {
                in_str = !in_str;
            }
            if !in_str && c == '/' && prev == '/' {
                cut = i - 1;
                break;
            }
            prev = c;
        }
        out.push_str(&line[..cut]);
        out.push('\n');
    }
    out
}

/// Every string literal in `text`, with `\u{..}` escapes decoded.
fn literals(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut lit = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('u') => {
                        let hex: String = chars
                            .by_ref()
                            .skip_while(|c| *c == '{')
                            .take_while(|c| *c != '}')
                            .collect();
                        if let Some(ch) =
                            u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                        {
                            lit.push(ch);
                        }
                    }
                    Some(other) => lit.push(other),
                    None => break,
                },
                other => lit.push(other),
            }
        }
        found.push(lit);
    }
    found
}

fn is_symbol_only(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| !c.is_alphanumeric() && !c.is_whitespace())
}

/// The strings the first argument of the call at `call_at` can take.
fn argument_strings(code: &str, call_at: usize) -> Vec<String> {
    let args = &code[call_at..];
    let first = args
        .split([',', ')'])
        .next()
        .unwrap_or("")
        .trim()
        .trim_start_matches('&');
    if first.starts_with('"') {
        return literals(first);
    }
    let ident: String = first
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if ident.is_empty() {
        return Vec::new();
    }
    // `const IDENT: &str = "..";` anywhere in the file.
    let const_decl = format!("const {ident}: &str =");
    if let Some(at) = code.find(&const_decl) {
        let rest = &code[at + const_decl.len()..];
        return literals(&rest[..rest.find(';').unwrap_or(rest.len())]);
    }
    // The nearest preceding `let ident =` or `for (ident,` binding.
    let before = &code[..call_at];
    let let_at = before.rfind(&format!("let {ident} ="));
    let for_at = before.rfind(&format!("for ({ident},"));
    match (let_at, for_at) {
        (Some(l), f) if f.is_none_or(|f| l > f) => {
            let rest = &before[l..];
            literals(&rest[..rest.find(';').unwrap_or(rest.len())])
        }
        (_, Some(f)) => {
            // Up to the loop body's `{` — not the `{` of a `\u{..}` escape.
            let rest = &before[f..];
            let body = rest
                .char_indices()
                .find(|&(i, c)| c == '{' && !rest[..i].ends_with('u'))
                .map_or(rest.len(), |(i, _)| i);
            literals(&rest[..body])
        }
        _ => Vec::new(),
    }
}

/// `file:line  [glyphs]` for every call that shapes only symbols.
fn offenders_in(path_label: &str, src: &str) -> Vec<String> {
    let code = strip_line_comments(src);
    let mut out = Vec::new();
    let needle = "from_simple_string(";
    let mut from = 0;
    while let Some(i) = code[from..].find(needle) {
        let at = from + i;
        let strings = argument_strings(&code, at + needle.len());
        if !strings.is_empty() && strings.iter().all(|s| is_symbol_only(s)) {
            let line = code[..at].lines().count();
            out.push(format!("{path_label}:{line}  {strings:?}"));
        }
        from = at + needle.len();
    }
    out
}

#[test]
fn no_widget_shapes_a_symbol_glyph_as_text() {
    let root = src_root();
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    files.sort();
    let mut offenders = Vec::new();
    for path in &files {
        let src = fs::read_to_string(path).expect("read source");
        let label = path.strip_prefix(&root).unwrap().display().to_string();
        offenders.extend(offenders_in(&label, &src));
    }
    assert!(
        offenders.is_empty(),
        "{} symbol glyph(s) shaped as TEXT via from_simple_string — draw them as \
         template icons (`crate::glyph_icon::draw_glyph_icon` with an `OpenIcon`), \
         which take their ink from the icon colour ladder:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator: the detector resolves every binding shape it relies on, and
/// lets text through.
#[test]
fn detector_resolves_literals_consts_lets_and_fors_and_passes_text() {
    let src = r#"
const CHECK: &str = "✓";
const LABEL: &str = "Name";
fn paint() {
    let a = LaidOutParagraph::from_simple_string("\u{00D7}", 12.0, ink);
    let b = LaidOutParagraph::from_simple_string(CHECK, 12.0, ink);
    let chevron = if open { "\u{25BC}" } else { "\u{25B6}" };
    let c = LaidOutParagraph::from_simple_string(chevron, 12.0, ink); // "x"
    for (glyph, r) in [("\u{2039}", p), ("\u{203A}", n)] {
        let d = LaidOutParagraph::from_simple_string(glyph, 12.0, ink);
    }
    let e = LaidOutParagraph::from_simple_string(LABEL, 12.0, ink);
    let f = LaidOutParagraph::from_simple_string("Save", 12.0, ink);
    let text = format!("{n} items");
    let g = LaidOutParagraph::from_simple_string(&text, 12.0, ink);
    let mixed = if x { "▶ More" } else { "▶" };
    let h = LaidOutParagraph::from_simple_string(mixed, 12.0, ink);
}
"#;
    let found = offenders_in("fixture.rs", src);
    let lines: Vec<usize> = found
        .iter()
        .map(|f| {
            f.split(':')
                .nth(1)
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect();
    assert_eq!(
        lines,
        vec![5, 6, 8, 10],
        "the four symbol calls (literal, const, let, for) are flagged and the \
         text calls (const label, literal word, formatted text, mixed) are not: {found:?}"
    );
}
