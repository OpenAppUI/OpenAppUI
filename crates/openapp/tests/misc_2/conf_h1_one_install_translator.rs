//! Heat 1 lane D — hunt U5-18 (RED-first, AP#15 source-presence idiom).
//!
//! ONE `install_translator` contract. The i18n crate's door
//! (`openapp-i18n/src/translator.rs`) takes a shareable `Rc<dyn Translator>`
//! and owns the slot's thread-owner / overwrite (REPLACEABLE, C9) semantics;
//! the umbrella forwards it as a re-export, without a wrapper of its own.
//! Rc, not Arc (coordinator ruling, heat 1): the slot is a main-thread
//! `thread_local!` and translators are not `Send`; an `Arc` would only add a
//! `clippy::arc_with_non_send_sync` allow at every install.
//!
//! The scan: every `pub fn` signature (read to its body's `{`) in the
//! umbrella's own source and in openapp-i18n's (the crates whose items the
//! umbrella reaches); comment lines skipped; `#[cfg(test)]` modules are not
//! special-cased (none declare a `pub fn install_*`). Findings are
//! `file:line — what`; GREEN only at zero.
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

/// `(crate-relative file, 1-based line, signature up to the body)` of every
/// `pub fn` in the umbrella-reachable crates.
fn pub_fn_signatures() -> Vec<(String, usize, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut out = Vec::new();
    for krate in ["openapp", "openapp-i18n"] {
        let mut files = Vec::new();
        rust_files(&crates.join(krate).join("src"), &mut files);
        files.sort();
        for file in files {
            let text = std::fs::read_to_string(&file).expect("readable source");
            let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
            let lines: Vec<&str> = lexed.without_comments().lines().collect();
            for (n, line) in lines.iter().enumerate() {
                let t = line.trim_start();
                if !t.starts_with("pub fn ") {
                    continue;
                }
                let mut sig = String::new();
                for next in lines.iter().skip(n).take(12) {
                    sig.push_str(next.trim());
                    sig.push(' ');
                    if next.contains('{') || next.trim_end().ends_with(';') {
                        break;
                    }
                }
                let sig = sig.split('{').next().unwrap_or("").trim().to_string();
                let rel = format!(
                    "{krate}/{}",
                    file.strip_prefix(crates.join(krate))
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                );
                out.push((rel, n + 1, sig));
            }
        }
    }
    out
}

/// Whether a root `pub use openapp_i18n::{…}` / `pub use openapp_i18n::name;`
/// in the umbrella's lib.rs names `name` (comment lines skipped).
fn umbrella_reexports_i18n(name: &str) -> bool {
    let text =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
    let code: Vec<&str> = lexed.without_comments().lines().collect();
    let mut i = 0;
    while i < code.len() {
        let t = code[i].trim();
        if t.starts_with("pub use openapp_i18n::") {
            let mut stmt = String::new();
            for l in &code[i..] {
                stmt.push_str(l.trim());
                stmt.push(' ');
                if l.contains(';') {
                    break;
                }
            }
            let names = stmt.trim_start_matches("pub use openapp_i18n::");
            if names
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|w| w == name)
            {
                return true;
            }
        }
        i += 1;
    }
    false
}

#[test]
fn exactly_one_install_translator_and_it_takes_an_rc() {
    let doors: Vec<_> = pub_fn_signatures()
        .into_iter()
        .filter(|(_, _, sig)| sig.starts_with("pub fn install_translator("))
        .collect();
    let mut found = Vec::new();
    if doors.len() != 1 {
        found.push(format!(
            "{} `pub fn install_translator` definitions (want exactly one, in openapp-i18n/src/translator.rs):\n    {}",
            doors.len(),
            doors.iter().map(|(f, n, s)| format!("{f}:{n} — {s}")).collect::<Vec<_>>().join("\n    ")
        ));
    }
    for (file, n, sig) in &doors {
        if !file.starts_with("openapp-i18n/src/translator.rs") {
            found.push(format!(
                "{file}:{n} — the door lives outside the i18n crate: {sig}"
            ));
        }
        if !sig.contains("Rc<dyn Translator>") || sig.contains("Arc<dyn Translator>") {
            found.push(format!(
                "{file}:{n} — the door does not take `Rc<dyn Translator>`: {sig}"
            ));
        }
    }
    if !umbrella_reexports_i18n("install_translator") {
        found.push("openapp/src/lib.rs — the umbrella does not re-export openapp_i18n's install_translator".to_string());
    }
    assert!(
        found.is_empty(),
        "one install_translator contract (hunt U5-18): the i18n crate's door takes `Rc<dyn Translator>`, the \
         umbrella forwards it unwrapped:\n  {}",
        found.join("\n  ")
    );
}

#[test]
fn no_umbrella_reachable_signature_takes_a_boxed_or_arced_translator() {
    let found: Vec<String> = pub_fn_signatures()
        .into_iter()
        .filter(|(_, _, sig)| {
            sig.contains("Box<dyn Translator>") || sig.contains("Arc<dyn Translator>")
        })
        .map(|(f, n, s)| format!("{f}:{n} — {s}"))
        .collect();
    assert!(
        found.is_empty(),
        "{} umbrella-reachable `Box<dyn Translator>` / `Arc<dyn Translator>` signature(s) — a translator \
         installs as a shareable `Rc<dyn Translator>` through ONE contract (hunt U5-18; \
         `install_default_translator` rides the same decision):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}
