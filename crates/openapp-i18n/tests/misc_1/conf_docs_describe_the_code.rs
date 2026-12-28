//! The crate's rustdoc describes the code as it is: the locale set the
//! committed data blob ships, the umbrella path of the formatters, the
//! watcher the hot-reload path uses, and no removed formatter.
//!
//! Source-presence over doc comments (`///`, `//!`) of `src/`, against the
//! blob manifest, the crate manifest and the umbrella's public-API listing.

use std::path::{Path, PathBuf};

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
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

/// `(file, line, text)` of every doc-comment line under `src/`.
fn all_doc_lines() -> Vec<(String, usize, String)> {
    let mut files = Vec::new();
    rust_files(&manifest_dir().join("src"), &mut files);
    let mut out = Vec::new();
    for file in files {
        let lexed = openapp_test_source::walk::read_source(&file).expect("source lexes");
        for comment in lexed
            .comments()
            .filter(|c| c.kind != openapp_test_source::walk::CommentKind::Plain)
        {
            out.push((
                file.display().to_string(),
                comment.line,
                comment.text.trim().to_owned(),
            ));
        }
    }
    out
}

fn shipped_locales() -> Vec<String> {
    let manifest =
        std::fs::read_to_string(manifest_dir().join("data/openapp_i18n_v01.manifest.json"))
            .expect("blob manifest");
    let at = manifest.find("\"locales\"").expect("locales key");
    let list = &manifest[at..];
    let list = &list[list.find('[').unwrap() + 1..list.find(']').unwrap()];
    let mut locales: Vec<String> = list
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_string())
        .collect();
    locales.sort();
    locales
}

#[test]
fn docs_that_list_the_blob_locales_list_the_shipped_set() {
    let shipped = shipped_locales();
    let mut hits = Vec::new();
    for (file, n, line) in all_doc_lines() {
        let mut rest = line.as_str();
        while let Some(open) = rest.find('{') {
            let tail = &rest[open + 1..];
            let Some(close) = tail.find('}') else { break };
            let inner = &tail[..close];
            let items: Vec<&str> = inner.split(',').map(str::trim).collect();
            let all_lang = items.len() >= 3
                && items
                    .iter()
                    .all(|s| s.len() == 2 && s.chars().all(|c| c.is_ascii_lowercase()));
            if all_lang {
                let mut listed: Vec<String> = items.iter().map(|s| s.to_string()).collect();
                listed.sort();
                if listed != shipped {
                    hits.push(format!(
                        "{file}:{n}: lists {{{inner}}}; the blob ships {shipped:?}"
                    ));
                }
            }
            rest = &tail[close..];
        }
    }
    assert!(
        hits.is_empty(),
        "docs list a locale set the blob does not ship:\n{}",
        hits.join("\n")
    );
}

#[test]
fn docs_name_the_umbrella_path_of_the_formatters() {
    let api = std::fs::read_to_string(manifest_dir().join("../../api/openapp.txt"))
        .expect("api baseline");
    assert!(
        !api.contains("\nopenapp::i18n::"),
        "the premise: the umbrella has no `openapp::i18n` module"
    );
    let hits: Vec<String> = all_doc_lines()
        .into_iter()
        .filter(|(_, _, l)| l.contains("openapp::i18n::format"))
        .map(|(f, n, l)| format!("{f}:{n}: {l}"))
        .collect();
    assert!(
        hits.is_empty(),
        "docs name `openapp::i18n::format`, which does not exist:\n{}",
        hits.join("\n")
    );
}

#[test]
fn docs_name_no_watcher_dependency_the_crate_does_not_have() {
    let cargo = std::fs::read_to_string(manifest_dir().join("Cargo.toml")).expect("crate manifest");
    let depends = cargo
        .lines()
        .any(|l| l.trim_start().starts_with("notify-debouncer-full"));
    if depends {
        return;
    }
    let hits: Vec<String> = all_doc_lines()
        .into_iter()
        .filter(|(_, _, l)| l.contains("notify-debouncer-full"))
        .map(|(f, n, l)| format!("{f}:{n}: {l}"))
        .collect();
    assert!(
        hits.is_empty(),
        "docs name notify-debouncer-full; the crate does not depend on it:\n{}",
        hits.join("\n")
    );
}

#[test]
fn docs_name_no_removed_formatter() {
    let mut files = Vec::new();
    rust_files(&manifest_dir().join("src"), &mut files);
    let defined = files.iter().any(|f| {
        std::fs::read_to_string(f)
            .unwrap()
            .contains("fn format_timestamp")
    });
    assert!(!defined, "the premise: format_timestamp was removed");
    let hits: Vec<String> = all_doc_lines()
        .into_iter()
        .filter(|(_, _, l)| l.contains("format_timestamp"))
        .map(|(f, n, l)| format!("{f}:{n}: {l}"))
        .collect();
    assert!(
        hits.is_empty(),
        "docs name the removed format_timestamp:\n{}",
        hits.join("\n")
    );
}
