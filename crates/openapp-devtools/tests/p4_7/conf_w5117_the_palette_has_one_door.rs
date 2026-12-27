//! **w5-117 — the instrument palette has ONE door (static arms).**
//!
//! 1. No DevTools source scopes a theme itself: `with_theme(` appears once in
//!    `src/`, inside `with_instrument_palette` — the door every mount of the
//!    tool goes through.
//! 2. The bare shell is not public: `DevToolsRoot::new` is `pub(crate)` and no
//!    `Default` impl hands the shell out — the only public mount is
//!    `build_devtools_root_widget()`, inside the palette.
//! 3. No DevTools test spells the palette's constant: a pane fixture takes its
//!    palette from `openapp_devtools::in_instrument_palette`, a mount of the
//!    tool from the door.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// `(path:line, line)` for every non-comment line of the `.rs` files under
/// `dir` that contains `needle`.
fn code_lines_containing(dir: &Path, needle: &str) -> Vec<(String, String)> {
    let mut files = Vec::new();
    rust_files(dir, &mut files);
    files.sort();
    let mut hits = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("readable source");
        for (i, line) in openapp_test_source::walk::lex(&text)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
            .enumerate()
        {
            if line.contains(needle) {
                let rel = file
                    .strip_prefix(crate_dir())
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .replace('\\', "/");
                hits.push((format!("{rel}:{}", i + 1), line.trim().to_string()));
            }
        }
    }
    hits
}

// SEAM-TEST-TAXONOMY: cell=THEME-SCOPE × L1; kind=source-presence; mechanism=`with_theme(` occurs exactly once in openapp-devtools/src, inside the body of `with_instrument_palette` — no pane or shell scopes a theme of its own
#[test]
fn only_the_door_scopes_a_theme() {
    let hits = code_lines_containing(&crate_dir().join("src"), "with_theme(");
    let door = std::fs::read_to_string(crate_dir().join("src/inner/window_widget.rs"))
        .expect("window_widget.rs");
    let body_start = door
        .find("pub fn with_instrument_palette(")
        .expect("[w5-117] the door `with_instrument_palette` exists");
    let body = &door[body_start
        ..door[body_start..]
            .find("\n}\n")
            .map_or(door.len(), |e| body_start + e)];
    assert!(
        body.contains("with_theme("),
        "[w5-117] the door scopes the palette through `with_theme`"
    );
    let others: Vec<String> = hits
        .iter()
        .filter(|(at, line)| {
            !(at.starts_with("src/inner/window_widget.rs:") && body.contains(line.as_str()))
        })
        .map(|(at, line)| format!("{at}: {line}"))
        .collect();
    assert!(
        others.is_empty(),
        "[w5-117] DevTools source scopes a theme outside the door (mount through `with_instrument_palette`):\n{}",
        others.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=THEME-SCOPE × L1; kind=source-presence; mechanism=`DevToolsRoot::new` is `pub(crate)` and no `impl Default for DevToolsRoot` exists — the bare shell cannot be mounted outside the palette from outside the crate
#[test]
fn the_bare_shell_is_not_public() {
    let src = std::fs::read_to_string(crate_dir().join("src/inner/window_widget.rs"))
        .expect("window_widget.rs");
    // The constructor takes an explicit private subject and is private. Parse
    // the actual signature: the privacy pin stays.
    assert!(
        private_shell(&src),
        "[w5-117] a bare shell constructor/default escapes the palette"
    );
}

// SEAM-TEST-TAXONOMY: cell=THEME-SCOPE × L1; kind=source-presence; mechanism=no file under openapp-devtools/tests names the palette constant — fixtures take the palette from `in_instrument_palette` or the door
#[test]
fn no_fixture_spells_the_palette() {
    let token = concat!("devtools_", "graphite");
    let hits = code_lines_containing(&crate_dir().join("tests"), token);
    let listed: Vec<String> = hits
        .iter()
        .map(|(at, line)| format!("{at}: {line}"))
        .collect();
    assert!(
        listed.is_empty(),
        "[w5-117] a DevTools fixture spells the palette's constant (take it from `openapp_devtools::in_instrument_palette`, or mount through the door):\n{}",
        listed.join("\n")
    );
}

fn private_shell(source: &str) -> bool {
    let file = syn::parse_file(source).expect("real shell source parses");
    let mut constructors = Vec::new();
    for item in file.items {
        let syn::Item::Impl(item) = item else {
            continue;
        };
        if !matches!(&*item.self_ty,syn::Type::Path(path) if path.path.segments.last().is_some_and(|s|s.ident=="DevToolsRoot"))
        {
            continue;
        }
        if item
            .trait_
            .as_ref()
            .is_some_and(|(_, path, _)| path.segments.last().is_some_and(|s| s.ident == "Default"))
        {
            return false;
        }
        for member in item.items {
            if let syn::ImplItem::Fn(member) = member
                && member.sig.ident == "new"
            {
                constructors.push(!matches!(member.vis, syn::Visibility::Public(_)));
            }
        }
    }
    constructors == [true]
}
#[test]
fn bare_shell_privacy_guard_rejects_public_missing_duplicate_and_default_doors() {
    assert!(private_shell(
        "impl DevToolsRoot {fn new(subject: Subject)->Self{todo!()}}"
    ));
    for source in ["impl DevToolsRoot {pub fn new(subject: Subject)->Self{todo!()}}",
        "impl DevToolsRoot {}","impl DevToolsRoot {fn new()->Self{todo!()} fn new(subject:Subject)->Self{todo!()}}",
        "impl DevToolsRoot {fn new()->Self{todo!()}} impl Default for DevToolsRoot {fn default()->Self{todo!()}}"] {
        assert!(!private_shell(source),"privacy guard let a bare shell escape: {source}");
    }
}
