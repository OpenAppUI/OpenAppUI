//! The crate's rustdoc describes the code as it is: module docs carry no
//! internal provenance, no doc names a removed painter escape hatch or a
//! retired renderer hook, the `TextStyle` doc counts the fields the struct
//! has, and a rendered constant link names a constant the umbrella exports.
//!
//! Source-presence over doc comments (`///`, `//!`) of `src/`, plus the
//! umbrella's public-API listing for the constant links.

use std::path::{Path, PathBuf};

fn manifest() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(manifest().join("src").join(rel)).expect("source file is readable")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("dir is readable") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn lexed(source: &str) -> openapp_test_source::walk::Lexed {
    openapp_test_source::walk::lex(source).expect("source lexes")
}

/// `(line number, text)` of every doc comment, read through the one lexer.
fn doc_lines(source: &str) -> Vec<(usize, String)> {
    lexed(source)
        .comments()
        .filter(|c| c.kind != openapp_test_source::walk::CommentKind::Plain)
        .map(|c| (c.line, c.text.trim().to_owned()))
        .collect()
}

/// The file's leading inner-doc block — the module's rendered doc: the inner
/// doc comments from the top of the file up to the first code or other
/// comment (inner docs of nested test modules are not part of it).
fn module_doc(source: &str) -> String {
    let lexed = lexed(source);
    let mut block = Vec::new();
    let mut end = 0;
    for comment in lexed.comments() {
        if comment.kind != openapp_test_source::walk::CommentKind::InnerDoc
            || !lexed.code()[end..comment.range.start].trim().is_empty()
        {
            break;
        }
        block.push(comment.text.trim().to_owned());
        end = comment.range.end;
    }
    block.join("\n")
}

#[test]
fn public_module_docs_carry_no_internal_provenance() {
    let markers = [
        "SCAFFOLD",
        "CoWriter",
        "GAPS.md",
        "DECISIONS.md",
        "Phase ",
        "docs.rs/openapp-widgets",
        "GR1",
        "GR5",
        "p6-0",
    ];
    let mut hits = Vec::new();
    for file in [
        "decoration.rs",
        "line_layout.rs",
        "rich_style.rs",
        "rich_doc.rs",
        "layout.rs",
    ] {
        let doc = module_doc(&read(file));
        for marker in markers {
            if doc.contains(marker) {
                hits.push(format!("{file}: module doc contains `{marker}`"));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "internal provenance in public module docs:\n{}",
        hits.join("\n")
    );
}

#[test]
fn no_doc_names_the_removed_painter_escape_hatch() {
    let mut files = Vec::new();
    rust_files(&manifest().join("src"), &mut files);
    let mut hits = Vec::new();
    for file in files {
        for (n, line) in doc_lines(&std::fs::read_to_string(&file).unwrap()) {
            if line.contains("skia_scope") {
                hits.push(format!("{}:{n}: {line}", file.display()));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "docs cite Painter::skia_scope, which does not exist:\n{}",
        hits.join("\n")
    );
}

#[test]
fn text_style_doc_counts_the_fields_the_struct_has() {
    let text = read("style.rs");
    let lexed = lexed(&text);
    let start = lexed
        .code()
        .find("pub struct TextStyle {")
        .expect("TextStyle");
    let body = &text[start..start + text[start..].find("\n}").unwrap()];
    let fields = body.lines().filter(|l| l.starts_with("    pub ")).count();
    let line_start = lexed.code()[..start].rfind('\n').map_or(0, |n| n + 1);
    let doc = lexed.doc_before(line_start);
    assert!(!doc.is_empty(), "TextStyle carries its doc");
    for line in doc.iter().map(|c| c.text) {
        let words: Vec<&str> = line
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        for pair in words.windows(2) {
            if pair[1] == "fields"
                && let Ok(n) = pair[0].parse::<usize>()
            {
                assert_eq!(
                    n, fields,
                    "TextStyle doc says {n} fields; the struct has {fields}: {line}"
                );
            }
        }
    }
}

#[test]
fn embed_renderer_docs_name_no_retired_hook() {
    let mut hits = Vec::new();
    for (n, line) in doc_lines(&read("doc_layout.rs")) {
        for retired in [
            "BlockRenderer",
            "block_overlay",
            "drag_policy",
            "Card w5-177",
            "Card R4",
            "Card R5",
        ] {
            if line.contains(retired) {
                hits.push(format!("doc_layout.rs:{n}: `{retired}`: {line}"));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "embed renderer docs name retired items:\n{}",
        hits.join("\n")
    );
}

#[test]
fn rendered_constant_links_name_umbrella_constants() {
    let api = std::fs::read_to_string(manifest().join("../../api/openapp.txt"))
        .expect("api baseline is readable");
    let mut hits = Vec::new();
    for file in ["doc_layout.rs", "rich_doc.rs"] {
        for (n, line) in doc_lines(&read(file)) {
            let mut rest = line.as_str();
            while let Some(at) = rest.find("[`") {
                let tail = &rest[at + 2..];
                let Some(close) = tail.find("`]") else { break };
                let path = &tail[..close];
                let name = path.rsplit("::").next().unwrap_or(path);
                let is_const = name.len() > 2
                    && name
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit());
                if is_const && !api.contains(&format!("openapp::{name}: const")) {
                    hits.push(format!(
                        "{file}:{n}: links `{path}`, which the umbrella does not export"
                    ));
                }
                rest = &tail[close..];
            }
        }
    }
    assert!(
        hits.is_empty(),
        "rendered docs link constants a user cannot name:\n{}",
        hits.join("\n")
    );
}
