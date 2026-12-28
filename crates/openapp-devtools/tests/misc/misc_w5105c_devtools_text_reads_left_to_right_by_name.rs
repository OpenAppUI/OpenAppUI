//! **DevTools' text takes its fallback direction BY NAME** (card `w5-105c`).
//!
//! openapp-text's fast-path constructors take a required fallback direction —
//! the direction of a text with no strong character. DevTools is a developer
//! tool with English-only chrome whose panes are laid out left to right; its
//! readouts (numbers, ids, paths) must not reorder with the inspected app's
//! direction. So every DevTools call passes ONE named constant,
//! `DEVTOOLS_TEXT_DIRECTION`, whose doc carries that reason — never a literal
//! direction, which would scatter the decision over sixty sites.
//!
//! A source arm over `src/`: every `from_simple_string*(` call ends in
//! `DEVTOOLS_TEXT_DIRECTION`, and no `Direction::Ltr` / `Direction::Rtl`
//! literal appears outside the constant's own definition.
//!
//! RED before the card: the calls pass no direction at all.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read_dir").flatten() {
        let p = entry.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// The source with every `//` comment removed (line comments and doc
/// comments), so prose never counts as a call or a literal.
fn code_only(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The argument list of every call to `from_simple_string*(` in `code`.
fn call_args(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = code;
    while let Some(i) = rest.find("from_simple_string") {
        let after = &rest[i..];
        let Some(open) = after.find('(') else { break };
        // Only a call: the name runs straight into its `(`.
        let name = &after[..open];
        if name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            let mut depth = 0usize;
            let mut end = open;
            for (j, c) in after[open..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + j;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            out.push(
                after[open + 1..end]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        rest = &after["from_simple_string".len()..];
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=every openapp-text fast-path call in openapp-devtools passes the named DEVTOOLS_TEXT_DIRECTION, and no literal direction appears in DevTools outside that constant
#[test]
fn devtools_text_takes_its_fallback_direction_by_name() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    files.sort();
    let mut calls = 0usize;
    let mut failures = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(&root).unwrap().display().to_string();
        let code = code_only(&std::fs::read_to_string(f).expect("read"));
        for args in call_args(&code) {
            calls += 1;
            let last = args
                .trim_end_matches(',')
                .rsplit(',')
                .next()
                .unwrap_or("")
                .trim()
                .to_owned();
            if !(last == "DEVTOOLS_TEXT_DIRECTION" || last.ends_with("::DEVTOOLS_TEXT_DIRECTION")) {
                failures.push(format!(
                    "{rel}: from_simple_string*({args}) — its last argument is `{last}`"
                ));
            }
        }
        let lines: Vec<&str> = code.lines().collect();
        for (n, line) in lines.iter().enumerate() {
            let literal = line.contains("Direction::Ltr") || line.contains("Direction::Rtl");
            // The one named constant, its value on its own line or the next
            // (rustfmt breaks a long `const` after the `=`).
            let the_constant = line.contains("const DEVTOOLS_TEXT_DIRECTION")
                || (n > 0
                    && lines[n - 1].trim_end().ends_with('=')
                    && lines[n - 1].contains("const DEVTOOLS_TEXT_DIRECTION"));
            if literal && !the_constant {
                failures.push(format!(
                    "{rel}:{}: a literal direction `{}`",
                    n + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        calls >= 50,
        "fixture sanity: DevTools builds its text through the fast path ({calls} calls found)"
    );
    assert!(
        failures.is_empty(),
        "[w5-105c DevTools] {} DevTools text sites do not take their fallback direction by name (DEVTOOLS_TEXT_DIRECTION)\n{}",
        failures.len(),
        failures.join("\n")
    );
}
