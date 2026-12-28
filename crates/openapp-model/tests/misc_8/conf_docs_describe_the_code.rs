//! The crate's rustdoc describes the code as it is: no other toolkit named as
//! the model's template, no `#[non_exhaustive]` claim for an exhaustive enum,
//! no "not `Clone`" claim for the cloneable `Notifier`, no "no signal graph"
//! claim for models whose tracked getters publish to signals, and every
//! `RangeModel::name` link names a method the file defines.
//!
//! Source-presence over the doc comments (`///`, `//!`) of `src/`.

use std::path::{Path, PathBuf};

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("src dir is readable") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(src_dir().join(rel)).expect("source file is readable")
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

fn module_doc(source: &str) -> String {
    lexed(source)
        .comments()
        .filter(|c| c.kind == openapp_test_source::walk::CommentKind::InnerDoc)
        .map(|c| c.text.trim().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether the item `pub enum <name>` carries `#[non_exhaustive]` among the
/// attribute lines directly above it (doc comments are blank in the code view).
fn enum_is_non_exhaustive(source: &str, name: &str) -> bool {
    let lexed = lexed(source);
    let code = lexed.code();
    let at = code
        .find(&format!("pub enum {name}"))
        .unwrap_or_else(|| panic!("`pub enum {name}` is in its file"));
    code[..at]
        .lines()
        .rev()
        .map(str::trim)
        .take_while(|l| l.is_empty() || l.starts_with("#["))
        .any(|l| l.starts_with("#[non_exhaustive]"))
}

#[test]
fn the_docs_name_no_other_toolkit_as_the_template() {
    let mut files = Vec::new();
    rust_files(&src_dir(), &mut files);
    let mut hits = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for (n, line) in doc_lines(&text) {
            let names_qt = line.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| {
                w == "Qt"
                    || (w.len() > 2
                        && w.starts_with('Q')
                        && w[1..2].chars().all(|c| c.is_ascii_uppercase())
                        && (w.ends_with("Model") || w.contains("Proxy")))
            });
            if names_qt {
                hits.push(format!("{}:{n}: {line}", file.display()));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "rustdoc frames the models on another toolkit:\n{}",
        hits.join("\n")
    );
}

#[test]
fn exhaustive_change_enums_are_not_documented_as_non_exhaustive() {
    for (file, name) in [
        ("list.rs", "ListChange"),
        ("table.rs", "TableChange"),
        ("tree.rs", "TreeChange"),
        ("grid.rs", "GridChange"),
        ("cell_value.rs", "CellValue"),
    ] {
        let text = read(file);
        if enum_is_non_exhaustive(&text, name) {
            continue;
        }
        let module = module_doc(&text);
        assert!(
            !module.contains("non_exhaustive"),
            "{file}: the module doc calls `{name}` #[non_exhaustive]; the enum is exhaustive"
        );
        let crate_doc = module_doc(&read("lib.rs"));
        let bad = crate_doc
            .lines()
            .find(|l| l.contains("non_exhaustive") && l.contains("change enums"));
        assert!(
            bad.is_none(),
            "lib.rs: the crate doc calls the change enums #[non_exhaustive]: {bad:?}"
        );
    }
}

#[test]
fn notifier_is_clone_and_no_doc_says_otherwise() {
    let subscription = read("subscription.rs");
    assert!(
        subscription.contains("impl<C> Clone for Notifier<C>"),
        "the premise: Notifier implements Clone"
    );
    let mut hits = Vec::new();
    let mut files = Vec::new();
    rust_files(&src_dir(), &mut files);
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for (n, line) in doc_lines(&text) {
            if line.contains("Notifier")
                && (line.contains("not `Clone`") || line.contains("non-`Clone`"))
            {
                hits.push(format!("{}:{n}: {line}", file.display()));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "docs call the cloneable Notifier non-Clone:\n{}",
        hits.join("\n")
    );
}

#[test]
fn models_that_publish_to_signals_are_not_documented_as_signal_free() {
    assert!(
        read("reactivity.rs").contains("Signal<u64>"),
        "the premise: models publish through signal channels"
    );
    let mut hits = Vec::new();
    for file in [
        "lib.rs",
        "tree.rs",
        "map_tree_model.rs",
        "list.rs",
        "table.rs",
        "vec_model.rs",
    ] {
        for (n, line) in doc_lines(&read(file)) {
            let l = line.to_lowercase();
            if l.contains("no signal graph")
                || l.contains("no signal-graph")
                || l.contains("not a signal")
            {
                hits.push(format!("{file}:{n}: {line}"));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "docs say the models bypass the signal graph:\n{}",
        hits.join("\n")
    );
}

#[test]
fn range_model_doc_links_name_methods_it_defines() {
    let text = read("range_model.rs");
    for (n, line) in doc_lines(&text) {
        let mut rest = line.as_str();
        while let Some(at) = rest.find("RangeModel::") {
            let tail = &rest[at + "RangeModel::".len()..];
            let name: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            // A method the file defines, or one the `ListModel` trait it
            // implements provides.
            let list = read("list.rs");
            let defines = |src: &str| {
                src.contains(&format!("fn {name}(")) || src.contains(&format!("fn {name}<"))
            };
            assert!(
                defines(&text) || defines(&list),
                "range_model.rs:{n}: links `RangeModel::{name}`, which neither the file nor ListModel defines"
            );
            rest = tail;
        }
    }
}
