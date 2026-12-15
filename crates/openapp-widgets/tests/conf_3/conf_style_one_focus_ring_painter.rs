//! **focus-outline — ONE focus ring, painted by ONE painter (source arm).**
//!
//! The keyboard focus ring is `openapp_style::defaults::focus_outline`, drawn
//! only through `openapp_widget::SurfacePaintState::paint_outline` /
//! `paint_outline_ring`. A `Styleable` control gets it from its resolved
//! `focus` slot; any other widget from the ONE helper
//! `pseudo_state_paint::default_focus_ring`, which is also the only place the
//! focus-visible gate is read to paint. This arm scans the widget crates'
//! production source and fails, naming file and line, on:
//!
//! * a `FOCUS_RING…` constant (the retired per-widget pads / alpha);
//! * any use of the retired `focus_ring_color`;
//! * a `.focus_ring()` read outside the helper module that is not the
//!   `focus_visible:` value handed to the style resolver — i.e. a widget
//!   deciding on its own to paint a ring.
//!
//! No exemption list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

fn roots() -> [PathBuf; 2] {
    let widgets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let widget = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src");
    [widgets, widget]
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Production lines only: everything before the file's first
/// `#[cfg(test)]`, with `//` comments stripped.
fn production_lines(src: &str) -> Vec<(usize, String)> {
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .enumerate()
        .take_while(|(_, l)| l.trim() != "#[cfg(test)]")
        .map(|(i, l)| (i + 1, l.to_string()))
        .collect()
}

#[test]
fn every_focus_ring_goes_through_the_one_painter() {
    let mut offenders = Vec::new();
    let mut scanned = 0;
    for root in roots() {
        let mut files = Vec::new();
        walk(&root, &mut files);
        for file in files {
            let src = fs::read_to_string(&file).expect("read source");
            scanned += 1;
            let name = file
                .strip_prefix(root.parent().unwrap_or(&root))
                .unwrap_or(&file)
                .display()
                .to_string();
            let helper = name.ends_with("pseudo_state_paint.rs");
            for (n, line) in production_lines(&src) {
                if line.contains("FOCUS_RING") {
                    offenders.push(format!(
                        "{name}:{n}: a FOCUS_RING constant — `{}`",
                        line.trim()
                    ));
                }
                if line.contains("focus_ring_color") {
                    offenders.push(format!(
                        "{name}:{n}: the retired focus_ring_color — use defaults::focus_outline"
                    ));
                }
                // A `.focus_ring()` that feeds the resolver's `focus_visible` state is
                // the resolver's input, not a hand-rolled ring: `focus_visible:` in a
                // literal, or `.with_focus_visible(..)` since api-leftovers-5 made
                // `PseudoStates` builder-only.
                let feeds_the_resolver =
                    line.contains("focus_visible:") || line.contains(".with_focus_visible(");
                if !helper && line.contains(".focus_ring()") && !feeds_the_resolver {
                    offenders.push(format!(
                        "{name}:{n}: a widget reads `.focus_ring()` to decide a ring itself — \
                         use its resolved focus slot or pseudo_state_paint::default_focus_ring"
                    ));
                }
            }
        }
    }
    assert!(
        scanned > 50,
        "harness control: scanned only {scanned} files"
    );
    assert!(
        offenders.is_empty(),
        "{} hand-rolled focus ring site(s):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
