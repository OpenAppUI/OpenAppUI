//! **owner-look — the thin-graphic and small-glyph reds are DERIVED
//! (AP#15 source-presence).**
//!
//! `docs/build/style-axes/owner-look.md` §1. The stock `error` is one vivid
//! red with white ink. Two needs it cannot meet as-is are met by derivations
//! in the token layer, shared with the focus ring's contrast walker
//! (`openapp_style::contrast::seek_contrast`):
//!
//! * `defaults::error_graphic(theme, ground)` — `error` moved by the smallest
//!   step that clears 3:1 against the ground a thin graphic is drawn on;
//!   every spell squiggle, ColorWell's "none" slash and the DevTools flame
//!   graph's budget line read it instead of the raw role;
//! * `defaults::badge_fill(theme)` — `error` darkened until `on_error` clears
//!   the rendered 11 px glyph gate; the Error badge reads it.
//!
//! Their values are pinned by `conf_stock_theme_role_contrast` and the
//! rendered `v22ld` probe; this module pins that the consumers READ them.
//!
//! AP#18: a site reverting to `ctx.app_theme().error` re-REDs its row.

#![forbid(unsafe_code)]

#[path = "../support/editor_source_calls.rs"]
mod editor_delegation;
use crate::rda_source;
use std::path::Path;

/// Comment-blind, whitespace-canonical source of `crates/<path>`.
fn code(path: &str) -> String {
    let full = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path);
    let raw = rda_source::read_to_string(&full)
        .unwrap_or_else(|e| panic!("read {}: {e}", full.display()));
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

#[test]
fn the_token_layer_derives_the_graphic_and_badge_reds() {
    let defaults = code("openapp-style/src/defaults.rs");
    let missing: Vec<&str> = [
        "pub fn error_graphic(theme: &Theme, ground: Color) -> Color",
        "pub fn badge_fill(theme: &Theme) -> Color",
    ]
    .into_iter()
    .filter(|sig| !defaults.contains(sig))
    .collect();
    assert!(
        missing.is_empty(),
        "owner-look: defaults.rs is missing {missing:?}"
    );
}

/// Every thin `error` graphic: the file must read `defaults::error_graphic(`
/// and no longer paint the raw `ctx.app_theme().error`.
const GRAPHIC_SITES: &[&str] = &[
    "openapp-widgets/src/editor/paint.rs",
    "openapp-widgets/src/rich_doc_area.rs",
    "openapp-widgets/src/color_picker.rs",
    "openapp-devtools/src/inner/panes_widget/flame_graph_paint.rs",
];

#[test]
fn every_thin_error_graphic_reads_the_derived_ink() {
    let mut offenders = Vec::new();
    assert!(editor_delegation::function_calls(
        &code("openapp-widgets/src/editor/paint.rs"),
        "paint_content",
        &["openapp_style", "defaults", "error_graphic"]
    ));
    for host in [
        "text_field",
        "text_area",
        "rich_text_field",
        "rich_text_area",
    ] {
        let path = format!("openapp-widgets/src/{host}.rs");
        let source = code(&path);
        if !editor_delegation::method_calls(
            &source,
            "Renderable",
            "paint",
            &["crate", "editor", "paint", "paint_content"],
        ) {
            offenders.push(format!(
                "{path}: does not delegate its actual paint to the shared error-graphic owner"
            ));
        }
        if source.contains("ctx.app_theme().error") {
            offenders.push(format!("{path}: still paints the raw error role"));
        }
    }
    for path in GRAPHIC_SITES {
        let src = code(path);
        if !src.contains("defaults::error_graphic(") {
            offenders.push(format!("{path}: does not read `defaults::error_graphic(`"));
        }
        if src.contains("ctx.app_theme().error") {
            offenders.push(format!(
                "{path}: still paints the raw `ctx.app_theme().error`"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "owner-look: thin error graphics must read the derived ink:\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
fn the_error_badge_reads_the_badge_fill() {
    let badge = code("openapp-widgets/src/badge.rs");
    assert!(
        badge.contains("defaults::badge_fill("),
        "owner-look: the Error badge's pill must read `defaults::badge_fill(theme)` \
         (the red darkened until the 11 px glyph clears the rendered gate)"
    );
}

#[test]
fn shared_error_graphic_delegation_cannot_live_only_in_comments_or_another_method() {
    let path = &["crate", "editor", "paint", "paint_content"];
    assert!(editor_delegation::method_calls(
        "impl Renderable for Field { fn paint() { crate::editor::paint::paint_content(); } }",
        "Renderable",
        "paint",
        path
    ));
    for source in [
        "impl Other for Field { fn paint() { crate::editor::paint::paint_content(); } }",
        "impl Renderable for Field { fn other() { crate::editor::paint::paint_content(); } }",
        "impl Renderable for Field { fn paint() { /* crate::editor::paint::paint_content(); */ } }",
        "impl Renderable for Field { fn paint() { let _ = \"crate::editor::paint::paint_content()\"; } }",
        "impl Renderable for Field { fn paint() { other::paint_content(); } }",
    ] { assert!(!editor_delegation::method_calls(source, "Renderable", "paint", path)); }
}
