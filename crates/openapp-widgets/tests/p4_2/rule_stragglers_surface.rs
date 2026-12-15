//! **rule-stragglers — the surface (AP#15 source-presence).**
//!
//! `docs/build/style-axes/rule-stragglers.md`:
//!
//! * the Toolbar takes its two rules as kind-typed HAIRLINE parts —
//!   `separator_style` (the vertical group separators) and `edge_rule_style`
//!   (the bottom edge rule);
//! * the token layer carries the derived inks the stragglers read —
//!   `defaults::border` (a control's only silhouette), `defaults::scroll_thumb`
//!   and its sibling `defaults::scroll_track`;
//! * the hand-rolled inks are GONE: the gray `DIVIDER_DEFAULT`, the
//!   mode-switched `MENU_PANEL_HAIRLINE_*` and `TEXT_FIELD_BORDER_*` constants,
//!   `defaults::hairline`, the ScrollArea's black `SCROLLBAR_INK` fallback, and
//!   every widget-local alpha that spelled a border / rule / thumb weight a
//!   second time.
//!
//! The Toolbar parts' reactivity, and every ink's role-following, is
//! witnessed by real mounts (`rule_stragglers_inks`, `rule_stragglers_parts`).
//!
//! AP#18: re-adding any deleted identifier, or removing a builder / fn,
//! re-REDs its arm.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

/// Comment-blind, whitespace-canonical source: a doc mention never satisfies a
/// signature (nor trips a deletion), and rustfmt wrapping never breaks one.
fn code(krate: &str, file: &str) -> String {
    let path = crates_dir().join(krate).join("src").join(file);
    let raw =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    xtask::walk::lex(&raw)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("( ", "(")
        .replace(" )", ")")
        .replace(", )", ")")
}

/// Every `.rs` file under `crates/<krate>/src`, comment-blind.
fn all_code(krate: &str) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let src = crates_dir().join(krate).join("src");
    let mut files = Vec::new();
    walk(&src, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let rel = path.strip_prefix(&src).expect("under src").to_path_buf();
            let file = rel.to_str().expect("utf-8").to_string();
            (rel, code(krate, &file))
        })
        .collect()
}

fn has_part_builder(code: &str, name: &str, kind: &str) -> bool {
    ["mut self", "self"].iter().any(|recv| {
        code.contains(&format!("pub fn {name}({recv}, style: {kind}) -> Self"))
            || code.contains(&format!(
                "pub fn {name}({recv}, style: openapp_widget::{kind}) -> Self"
            ))
    })
}

#[test]
fn toolbar_takes_its_two_rules_as_hairline_parts() {
    let toolbar = code("openapp-widgets", "toolbar.rs");
    let missing: Vec<&str> = ["separator_style", "edge_rule_style"]
        .into_iter()
        .filter(|name| !has_part_builder(&toolbar, name, "HairlineStyle"))
        .collect();
    assert!(
        missing.is_empty(),
        "rule-stragglers: toolbar.rs is missing `pub fn <part>(mut self, style: \
         HairlineStyle) -> Self` for {missing:?}"
    );
}

#[test]
fn the_token_layer_carries_the_derived_inks() {
    let defaults = code("openapp-style", "defaults.rs");
    let missing: Vec<&str> = ["border", "scroll_thumb", "scroll_track"]
        .into_iter()
        .filter(|name| !defaults.contains(&format!("pub fn {name}(theme: &Theme) -> Color")))
        .collect();
    assert!(
        missing.is_empty(),
        "rule-stragglers: defaults.rs is missing `pub fn <name>(theme: &Theme) -> \
         Color` for {missing:?}"
    );
}

/// Identifiers that may not appear in any `src/` file of the two crates.
const DELETED_EVERYWHERE: &[&str] = &[
    "DIVIDER_DEFAULT",
    "MENU_PANEL_HAIRLINE_LIGHT",
    "MENU_PANEL_HAIRLINE_DARK",
    "TEXT_FIELD_BORDER_LIGHT",
    "TEXT_FIELD_BORDER_DARK",
    "defaults::hairline(",
    "pub fn hairline(",
    "SCROLLBAR_INK",
];

/// Widget-local weights that spelled a border / rule / thumb alpha a second
/// time: `(file, identifier)`.
const DELETED_LOCALS: &[(&str, &str)] = &[
    ("split_button.rs", "HAIRLINE_ALPHA"),
    ("switch.rs", "TRACK_HAIRLINE_ALPHA"),
    ("group_box.rs", "DEFAULT_BORDER_ALPHA"),
    ("combobox.rs", "DROPDOWN_BORDER_ALPHA"),
    ("dropdown.rs", "const BORDER_ALPHA"),
    ("menu_button.rs", "const BORDER_ALPHA"),
    ("date_picker.rs", "const BORDER_ALPHA"),
    ("scroll.rs", "SCROLLBAR_THUMB_ALPHA"),
    ("scroll.rs", "SCROLLBAR_TRACK_ALPHA"),
];

#[test]
fn the_hand_rolled_inks_are_gone() {
    let mut found = Vec::new();
    for krate in ["openapp-style", "openapp-widgets"] {
        for (file, code) in all_code(krate) {
            for ident in DELETED_EVERYWHERE {
                if code.contains(ident) {
                    found.push(format!("{krate}/src/{}: `{ident}`", file.display()));
                }
            }
        }
    }
    for (file, ident) in DELETED_LOCALS {
        if code("openapp-widgets", file).contains(ident) {
            found.push(format!("openapp-widgets/src/{file}: `{ident}`"));
        }
    }
    assert!(
        found.is_empty(),
        "rule-stragglers: hand-rolled inks still referenced (read defaults::rule / \
         defaults::border / defaults::scroll_thumb instead):\n  {}",
        found.join("\n  ")
    );
}
