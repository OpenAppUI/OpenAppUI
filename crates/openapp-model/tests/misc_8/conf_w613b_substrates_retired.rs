//! **The test substrates retire; a witness holds a `Notifier`** (card `w6-13b`).
//!
//! `ListSubstrate` / `TableSubstrate` were doc-hidden `Rc<Notifier<_>>`
//! harnesses: Clone, `push` / `emit` sugar and a public `listener_count`. Since
//! w6-13a a `Notifier` is itself a cheap Clone handle, so they give nothing a
//! `Notifier` does not — and each was public surface a non-test consumer could
//! name. The count a witness reads has ONE door: `Notifier::listener_count`,
//! behind the house test gate `#[cfg(any(test, feature = "__test-support"))]`.
//!
//! - arm a — no substrate type and no substrate re-export in openapp-model src;
//! - arm b — no code line names a substrate anywhere in crates/ or examples/;
//! - arm c — `fn listener_count` is declared once in openapp-model src, on
//!   `Notifier`, behind the test gate;
//! - arm d — no ungated `#[doc(hidden)] pub fn` in openapp-model src that only
//!   tests read (a test-only door sits behind the test gate, not in every
//!   consumer's public API).
//!
//! Each arm is decided from the tree (AP#15 source presence) and names its
//! offenders by exact line.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

/// The retired names, spelled so this file does not name them itself.
const SUBSTRATES: [&str; 2] = [concat!("List", "Substrate"), concat!("Table", "Substrate")];

/// The house test gate (openapp-model `__test-support`; proxy/mapped.rs uses it).
const TEST_GATE: &str = "#[cfg(any(test, feature = \"__test-support\"))]";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if name == "target" || name.starts_with('.') {
                continue;
            }
            rust_files(&path, out);
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// `(relative path, raw lines)` of every `.rs` file under `dirs`, sorted.
fn sources(dirs: &[&str]) -> Vec<(String, Vec<String>)> {
    let root = root();
    let mut files = Vec::new();
    for dir in dirs {
        rust_files(&root.join(dir), &mut files);
    }
    files.sort();
    files
        .into_iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            let rel = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .display()
                .to_string();
            Some((rel, text.lines().map(str::to_string).collect()))
        })
        .collect()
}

/// The compiled code of a file, line by line: comments blanked, and the code
/// of fenced doc examples (doctests compile) un-prefixed.
fn code_lines(lines: &[String]) -> Vec<String> {
    let text = lines.join("\n");
    let lexed = openapp_test_source::walk::lex(&text).expect("source-presence input must lex");
    // A doc line comment's prose, by its line (the one lexer types it).
    let docs: std::collections::HashMap<usize, &str> = lexed
        .comments()
        .filter(|c| !c.block && c.kind != openapp_test_source::walk::CommentKind::Plain)
        .map(|c| (c.line, c.text))
        .collect();
    let mut out = Vec::new();
    let mut in_fence = false;
    for (i, line) in lexed.without_comments().lines().enumerate() {
        if let Some(rest) = docs.get(&(i + 1)).filter(|_| line.trim().is_empty()) {
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            if rest.trim_start().starts_with("```") {
                in_fence = !in_fence;
                out.push(String::new());
            } else if in_fence {
                // `# ` hides a doctest line from the rendered docs; it still compiles.
                out.push(rest.strip_prefix("# ").unwrap_or(rest).to_string());
            } else {
                out.push(String::new());
            }
            continue;
        }
        in_fence = false;
        out.push(line.to_string());
    }
    out
}

// Heat 3 / U5-4: `strip_comment` (a hand-rolled per-line `//` cutter) is retired —
// `code_lines` reads the one lexer (`openapp_test_source::walk`).

/// Does `code` name `word` as a whole identifier?
fn names(code: &str, word: &str) -> bool {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(word).any(|(i, _)| {
        let before = code[..i].chars().next_back();
        let after = code[i + word.len()..].chars().next();
        !before.is_some_and(ident) && !after.is_some_and(ident)
    })
}

/// The type an `impl` header line implements for (`impl<…> T<…> {` → `T`,
/// `impl<…> Tr for T<…> {` → `T`), or `None` when the line is no impl header.
fn impl_type(code: &str) -> Option<String> {
    let rest = code.trim_start().strip_prefix("impl")?;
    if !(rest.starts_with('<') || rest.starts_with(' ')) {
        return None;
    }
    let mut rest = rest.trim_start();
    if rest.starts_with('<') {
        let mut depth = 0usize;
        let mut end = 0;
        for (i, c) in rest.char_indices() {
            match c {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        end = i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        rest = rest[end..].trim_start();
    }
    let head = rest
        .split('{')
        .next()
        .unwrap_or(rest)
        .split(" where ")
        .next()
        .unwrap_or(rest);
    let ty = head.split_once(" for ").map_or(head, |(_, ty)| ty).trim();
    let ty = ty.split('<').next().unwrap_or(ty);
    Some(ty.rsplit("::").next().unwrap_or(ty).trim().to_string())
}

#[test]
fn a_no_substrate_type_or_re_export_in_model_src() {
    let mut offenders = Vec::new();
    for (file, raw) in sources(&["crates/openapp-model/src"]) {
        for (n, code) in code_lines(&raw).iter().enumerate() {
            let t = code.trim_start();
            let declares = SUBSTRATES.iter().any(|s| {
                t.starts_with(&format!("pub struct {s}"))
                    || (t.starts_with("pub use ") && names(t, s))
            });
            if declares {
                offenders.push(format!("{file}:{}", n + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} substrate declaration / re-export line(s) in openapp-model src — a witness holds a `Notifier` (a Clone handle since w6-13a), the substrates retire: {}",
        offenders.len(),
        offenders.join(", "),
    );
}

#[test]
fn b_no_code_names_a_substrate() {
    let mut offenders = Vec::new();
    for (file, raw) in sources(&["crates", "examples"]) {
        // Reading comments out is the slow step, and it adds no name: a file
        // whose raw text has neither name has no code line that names one.
        if !raw.iter().any(|l| SUBSTRATES.iter().any(|s| l.contains(s))) {
            continue;
        }
        for (n, code) in code_lines(&raw).iter().enumerate() {
            if SUBSTRATES.iter().any(|s| names(code, s)) {
                offenders.push(format!("{file}:{}", n + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} code line(s) still name a retired substrate — hold a `Notifier<ListChange>` / `Notifier<TableChange>` (push → notify(&ListChange::Inserted {{ .. }}), emit(c) → notify(&c), notifier() → clone()): {}",
        offenders.len(),
        offenders.join(", "),
    );
}

#[test]
fn c_the_listener_count_has_one_gated_door_on_notifier() {
    let mut doors = Vec::new();
    let mut offenders = Vec::new();
    for (file, raw) in sources(&["crates/openapp-model/src"]) {
        let code = code_lines(&raw);
        let joined = raw.join("\n");
        let lexed =
            openapp_test_source::walk::lex(&joined).expect("source-presence input must lex");
        let bare: Vec<&str> = lexed.without_comments().lines().collect();
        let mut owner: Option<String> = None;
        for (n, line) in code.iter().enumerate() {
            if let Some(ty) = impl_type(line) {
                owner = Some(ty);
            }
            if !line.contains("fn listener_count(") {
                continue;
            }
            let at = format!("{file}:{}", n + 1);
            // The attribute / doc lines directly above the declaration (a doc
            // line is blank in the one lexer's comment-blanked view).
            let mut gated = false;
            let mut k = n;
            while k > 0 {
                let above = bare[k - 1].trim();
                if above.is_empty() || above.starts_with("#[") {
                    gated |= above == TEST_GATE;
                    k -= 1;
                } else {
                    break;
                }
            }
            let on_notifier = owner.as_deref() == Some("Notifier");
            if on_notifier && gated {
                doors.push(at);
            } else {
                offenders.push(format!(
                    "{at} ({}{})",
                    if on_notifier {
                        "on Notifier"
                    } else {
                        "not on Notifier"
                    },
                    if gated {
                        ", gated"
                    } else {
                        ", not behind the test gate"
                    },
                ));
            }
        }
    }
    assert!(
        offenders.is_empty() && doors.len() == 1,
        "the listener count must have ONE door — `Notifier::listener_count` behind `{TEST_GATE}` — found {} gated door(s) on Notifier and {} other declaration(s): {}",
        doors.len(),
        offenders.len(),
        offenders.join(", "),
    );
}

/// Every non-test source outside openapp-model src.
fn sources_outside_tests() -> Vec<(String, Vec<String>)> {
    let mut all = sources(&["crates", "examples"]);
    all.retain(|(file, _)| {
        let test = file.contains("/tests/") || file.contains("/benches/");
        !test && !file.starts_with("crates/openapp-model/src/")
    });
    all
}

/// Does the code of any of `sources` name `ident`? Only a file whose raw text
/// has the name is lexed.
fn read_in(sources: &[(String, Vec<String>)], ident: &str) -> bool {
    sources.iter().any(|(_, raw)| {
        raw.iter().any(|line| line.contains(ident))
            && code_lines(raw).iter().any(|line| names(line, ident))
    })
}

#[test]
fn d_no_ungated_hidden_pub_fn_only_tests_read() {
    let outside = sources_outside_tests();
    let mut offenders = Vec::new();
    for (file, raw) in sources(&["crates/openapp-model/src"]) {
        let code = code_lines(&raw);
        let joined = raw.join("\n");
        let lexed =
            openapp_test_source::walk::lex(&joined).expect("source-presence input must lex");
        let bare: Vec<&str> = lexed.without_comments().lines().collect();
        for (n, line) in code.iter().enumerate() {
            let Some(rest) = line.trim_start().strip_prefix("pub fn ") else {
                continue;
            };
            let ident: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let mut hidden = false;
            let mut gated = false;
            let mut k = n;
            while k > 0 {
                let above = bare[k - 1].trim();
                if above.is_empty() || above.starts_with("#[") {
                    hidden |= above == "#[doc(hidden)]";
                    gated |= above.starts_with("#[cfg(");
                    k -= 1;
                } else {
                    break;
                }
            }
            if hidden && !gated && !read_in(&outside, &ident) {
                offenders.push(format!("{file}:{} `{ident}`", n + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} ungated `#[doc(hidden)] pub fn`(s) in openapp-model src that only tests read — gate each behind `{TEST_GATE}`: {}",
        offenders.len(),
        offenders.join(", "),
    );
}
