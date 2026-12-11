//! **AX relations and opt-outs have ONE storage: the arena** (card `w5-08`).
//!
//! A node's label-association edge and its AT opt-out used to be stored two
//! ways. The arena kept `described_by` / `error_message` as sidecars pruned on
//! remove. `labelled_by` and suppression were per-widget hook pairs, copied by
//! hand: a field, an `accessibility_hidden` builder and an
//! `accessibility_suppressed` override in 40 widgets, and a labelled_by field
//! + getter + setter in ten. A widget without the copies silently dropped the
//! association.
//!
//! The one mechanism: the arena's capability record. `labelled_by` is a
//! sidecar pruned both ways on remove, and suppression is a node capability
//! read ONCE at insert from the shared `openapp_widget::Accessible` builder.
//! This arm pins that no widget brings its own copy back.
//!
//! RED before w5-08: 10 labelled_by getter + setter overrides, 40
//! `accessibility_suppressed` overrides, 40 inherent `accessibility_hidden`
//! builders, and the trait hooks themselves.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use crate::style_support::scan::production_lines;

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).expect("read_dir").flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The per-widget copies the one storage replaced.
const COPIES: &[(&str, &str)] = &[
    (
        "fn accessibility_labelled_by(",
        "a labelled_by getter (the edge lives in the arena)",
    ),
    // A widget's setter takes the label alone; the arena's ONE write door takes
    // `(target, label)` and is the storage itself.
    (
        "fn set_accessibility_labelled_by(&mut self, label",
        "a labelled_by setter on the widget",
    ),
    (
        "fn set_accessibility_labelled_by(&mut self, _label",
        "a labelled_by setter on the widget",
    ),
    (
        "fn accessibility_suppressed(",
        "a suppression hook (a node capability now)",
    ),
    (
        "pub fn accessibility_hidden(mut self)",
        "an inherent opt-out builder (use `Accessible`)",
    ),
];

#[test]
fn ax_relations_and_opt_outs_live_only_in_the_arena() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut offenders = Vec::new();
    for krate in ["openapp-widgets", "openapp-widget", "openapp-devtools"] {
        let src = crates.join(krate).join("src");
        let mut files = Vec::new();
        walk(&src, &mut files);
        files.sort();
        for f in files {
            let text = fs::read_to_string(&f).unwrap_or_default();
            let rel = f
                .strip_prefix(&crates)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            for (line, code) in production_lines(&text) {
                for (needle, what) in COPIES {
                    if code.contains(needle) {
                        offenders.push(format!("{rel}:{line}: {what}"));
                    }
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} per-widget AX relation / opt-out copies (the arena's capability record is the one \
         storage):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
