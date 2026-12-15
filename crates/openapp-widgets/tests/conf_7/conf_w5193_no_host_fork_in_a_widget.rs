//! W5-195 widens the original w5-193 guard to every host predicate in widgets and style.
//! Card `w5-193` (RED-first) — no `cfg(target_os` in a widget.
//!
//! The cross-platform rule: a widget calls ONE door and the host answers
//! through the platform's policy; a per-host behaviour fork never sits in
//! `openapp-widgets`. The correction menu's native-vs-fallback choice
//! (`present_context_menu`) forked on `#[cfg(target_os = "macos")]`; the
//! decision now lives behind the platform-services door
//! (`openapp_platform_services::native_context_menu`), which answers `Some`
//! only where the host has a native menu.
//!
//! The scan: every `.rs` file under `crates/openapp-widgets/src`, comment
//! lines skipped, for the literal `cfg(target_os` — the card's arm, kept
//! literal by the coordinator's ruling. `cfg!(target_os` (the Ctrl-click
//! forks) and `cfg(all(…, target_os` (the spellcheck OS delegate) do not
//! contain it; those seven sites are card w5-195's.
//!
//! RED by file:line until w5-193 lands (three lines of the correction menu's
//! fork on sniff 5de36a0eac); green with no allow-list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The lexer discards comments and treats string contents as literals. Every
/// target_os predicate remains a token, including cfg!, nested cfg and tests.
fn host_forks(label: &str, text: &str) -> Vec<String> {
    fn collect(tokens: proc_macro2::TokenStream, label: &str, hits: &mut Vec<String>) {
        for token in tokens {
            match token {
                proc_macro2::TokenTree::Ident(id) if id == "target_os" => {
                    hits.push(format!("{label}:{}", id.span().start().line))
                }
                proc_macro2::TokenTree::Group(group) => collect(group.stream(), label, hits),
                _ => {}
            }
        }
    }
    let mut hits = Vec::new();
    collect(
        text.parse().expect("Rust source must lex"),
        label,
        &mut hits,
    );
    hits
}

#[test]
fn no_widget_source_forks_on_the_host_os() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let mut found = Vec::new();
    for crate_name in ["openapp-widgets", "openapp-style", "openapp-text"] {
        let src = workspace.join("crates").join(crate_name).join("src");
        let mut files = Vec::new();
        rust_files(&src, &mut files);
        files.sort();
        assert!(!files.is_empty(), "source tree is readable: {crate_name}");
        for file in files {
            let text = std::fs::read_to_string(&file).expect("readable source");
            let label = format!(
                "{crate_name}/{}",
                file.strip_prefix(&src).unwrap().display()
            );
            found.extend(host_forks(&label, &text));
        }
    }

    assert!(
        found.is_empty(),
        "{} target_os predicate(s) in widget/style source — a widget calls ONE door and the host \
         answers through the platform-services policy (the cross-platform rule; w5-193 / w5-195):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

#[test]
fn the_scanner_catches_all_host_predicates_and_ignores_literals() {
    let text = "#[cfg(target_os = \"macos\")]\nfn native() {}\n#[cfg(all(test, target_os = \"macos\"))]\nfn test_only() {}\nfn macro_fork(){if cfg!(target_os = \"linux\") {}}\n// target_os is historical\n/* target_os is historical */\nfn clean(){let _=\"target_os\";}";
    assert_eq!(host_forks("w.rs", text), vec!["w.rs:1", "w.rs:3", "w.rs:5"]);
    assert!(host_forks("clean.rs", "#[cfg(feature=\"target_os\")] fn clean() {}").is_empty());
}
