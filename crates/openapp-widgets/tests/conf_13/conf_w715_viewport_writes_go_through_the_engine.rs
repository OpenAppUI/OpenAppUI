//! Card `w7-15` (arm (a), RED-first in w7-15a) — no widget writes a scroll
//! viewport's offset by hand; every scroll goes through the engine.
//!
//! The engine (`openapp-widget`'s `scroll_viewport.rs` + the runtime) owns
//! the wheel, the extents, the bar, the thumb drag and the reveal. Hosts still
//! spell their own follows, resets and keys straight onto the controller —
//! `offset.set` / `offset.set_if_changed` / `offset.update` (unclamped: the controller's own doc says
//! direct writes skip the clamp), and the hand-computed positions `scroll_to`,
//! `scroll_by`, `ensure_visible`. Each such line is a second scroll engine.
//! The doors that replace them: `MountedNode::reveal_content` (a follow: a
//! rect of the host's own viewport content), `ScrollViewport::keyboard()` (the
//! viewport keys), and the controller's existing clamped resets
//! `scroll_to_top` / `scroll_to_bottom` (allowed — they ARE the reset door).
//!
//! RED by file:line until every host is on the doors: w7-15b moves the
//! popups, collections, SheetView, ScrollArea and the DevTools panes; w7-15c
//! the four editors, then `ScrollController.offset` goes read-only and this
//! arm stays as its witness. Production code only: `#[cfg(test)]`
//! module bodies and comment lines are skipped; a `Findable::scroll_to` call
//! is not a controller write (the receiver rule below).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

/// Controller writes: the receiver is a viewport controller (`…scroll.` /
/// `…controller.` / `…controller().`) and the call writes a hand-computed
/// offset. The clamped resets `scroll_to_top` / `scroll_to_bottom` are the
/// reset door and are not listed.
const WRITES: &[&str] = &[
    "offset.set(",
    "offset.set_if_changed(",
    "offset.update(",
    "scroll_by(",
    "scroll_to(",
    "ensure_visible(",
];
const RECEIVERS: &[&str] = &["scroll.", "controller.", "controller()."];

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

/// The 1-based line numbers inside `#[cfg(test)] mod … { … }` bodies.
fn test_module_lines(lines: &[&str]) -> std::collections::HashSet<usize> {
    let mut skipped = std::collections::HashSet::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim_start().starts_with("#[cfg(test)]") {
            // The attribute's item: the next non-attribute line.
            let mut j = i + 1;
            while j < lines.len() && lines[j].trim_start().starts_with("#[") {
                j += 1;
            }
            if j < lines.len() && lines[j].trim_start().contains("mod ") && lines[j].contains('{') {
                let mut depth: i32 = 0;
                let mut k = j;
                loop {
                    depth += lines[k].matches('{').count() as i32;
                    depth -= lines[k].matches('}').count() as i32;
                    skipped.insert(k + 1);
                    if depth <= 0 || k + 1 >= lines.len() {
                        break;
                    }
                    k += 1;
                }
                i = k + 1;
                continue;
            }
        }
        i += 1;
    }
    skipped
}

/// `file` from its crate directory on (`openapp-widgets/src/…`), so the
/// listing is the same on every machine and checkout.
fn crate_relative(file: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in file.components() {
        match c {
            std::path::Component::ParentDir => {
                parts.pop();
            }
            std::path::Component::CurDir => {}
            other => parts.push(other.as_os_str().to_string_lossy().into_owned()),
        }
    }
    match parts.iter().rposition(|p| p == "crates") {
        Some(i) => parts[i + 1..].join("/"),
        None => file.display().to_string(),
    }
}

fn controller_write(line: &str) -> bool {
    WRITES
        .iter()
        .any(|w| RECEIVERS.iter().any(|r| line.contains(&format!("{r}{w}"))))
}

#[test]
fn no_widget_writes_a_scroll_viewport_offset_outside_the_engine() {
    let widgets = Path::new(env!("CARGO_MANIFEST_DIR"));
    let roots = [widgets.join("src"), widgets.join("../openapp-devtools/src")];
    let mut found = Vec::new();
    for root in &roots {
        let mut files = Vec::new();
        rust_files(root, &mut files);
        files.sort();
        for file in files {
            let text = std::fs::read_to_string(&file).expect("readable source");
            // The one lexer's comment-blanked view (`xtask::walk`).
            let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
            let lines: Vec<&str> = lexed.without_comments().lines().collect();
            let skipped = test_module_lines(&lines);
            for (n, line) in lines.iter().enumerate() {
                let trimmed = line.trim_start();
                if skipped.contains(&(n + 1)) {
                    continue;
                }
                if controller_write(line) {
                    found.push(format!("{}:{} — {}", crate_relative(&file), n + 1, trimmed));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} hand-written scroll-viewport write(s) outside the engine — each is a second scroll engine; \
         move it onto `MountedNode::reveal_content` (a follow / reveal), `ScrollViewport::keyboard()` \
         (the viewport keys) or the controller's `scroll_to_top` / `scroll_to_bottom` (a reset):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

/// The scanner's own rules: a `#[cfg(test)]` module body is skipped, a
/// comment line is skipped, a `Findable::scroll_to` (receiver `f.`) is not a
/// controller write, the reset door is allowed, and the write shapes are
/// caught.
#[test]
fn the_scanner_skips_test_modules_comments_and_non_controller_receivers() {
    let src = [
        "fn prod() { self.scroll.offset.set(p); }",
        "// self.scroll.offset.set(p);",
        "fn find() { f.scroll_to(m.clone()); }",
        "fn reset() { self.controller().scroll_to_top(); }",
        "#[cfg(test)]",
        "mod tests {",
        "    fn t() { body.scroll.offset.set(p); }",
        "}",
        "fn after() { self.scroll.scroll_by(d); }",
        "fn guarded() { self.scroll.offset.set_if_changed(p); }",
    ];
    let lexed = xtask::walk::lex(&src.join("\n")).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    let skipped = test_module_lines(&lines);
    let hits: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(n, l)| !skipped.contains(&(n + 1)) && controller_write(l))
        .map(|(n, _)| n + 1)
        .collect();
    assert_eq!(hits, vec![1, 9, 10], "prod, the code after the test module and a change-guarded write; the reset door is allowed");
}

/// The listing names a site from its crate directory on, whatever the
/// checkout: `.../crates/openapp-widgets/src/x.rs` and a `..`-joined path both
/// print as `openapp-widgets/src/x.rs`.
#[test]
fn the_listing_names_sites_from_the_crate_directory() {
    assert_eq!(
        crate_relative(Path::new("/a/b/crates/openapp-widgets/src/x.rs")),
        "openapp-widgets/src/x.rs"
    );
    assert_eq!(
        crate_relative(Path::new(
            "/a/crates/openapp-widgets/../openapp-devtools/src/inner/y.rs"
        )),
        "openapp-devtools/src/inner/y.rs"
    );
}
