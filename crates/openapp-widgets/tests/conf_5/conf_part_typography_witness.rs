//! ===========================================================================
//! **A widget-painted LABEL can be sized without its body** (w3-21's datum).
//! ===========================================================================
//!
//! styleable-adoption family 4 retired `TabPanel::label_font_size`,
//! `DisclosureGroup::header_font_size` and `TableView::header_font_size` onto
//! `Styled::font_size` — the one spelling of a widget's type size. But
//! `font_size` is INHERITED: on a tab panel, a disclosure group or a table it
//! sizes the bodies' / cells' text too, so the capability the private builders
//! had — size the tab labels / the header ALONE — is gone.
//! A workaround builder would be the private vocabulary again.
//!
//! The shape w3-21 defines instead: a kind-typed PART that carries typography
//! (a part kind with a `font_size` field, beside `SurfaceStyle` /
//! `InkSurfaceStyle` / `HairlineStyle`), consumed through a `<part>_style(..)`
//! builder on the widget that paints the label. This arm names the gap on the
//! two widgets that lost the capability; it goes green when w3-21 lands the
//! kind and those two builders.
//!
//! # Detector
//!
//! Source-presence (AP#15) over PRODUCTION lines: a `pub struct` in
//! `openapp-widget/src/parts.rs` with a `pub font_size` field is a typography
//! part kind; a `pub fn <name>_style(mut self, <arg>: <path>::<Kind>)` on the
//! widget's file taking such a kind is the label part.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::fs;
use std::path::PathBuf;

use crate::style_support::scan::{production_lines, widgets_src};

/// The widgets whose private label-size builder family 4 retired, and the
/// label each paints itself.
const LABEL_HOSTS: &[(&str, &str, &str)] = &[
    ("TabPanel", "tab_panel.rs", "the tab labels"),
    ("DisclosureGroup", "disclosure_group.rs", "the header label"),
    ("TableView", "table_view.rs", "the sticky header labels"),
];

fn parts_source() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src/parts.rs");
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Every `pub struct` whose body declares a `pub font_size` field.
fn typography_part_kinds(source: &str) -> Vec<String> {
    let mut kinds = Vec::new();
    let mut current: Option<String> = None;
    for (_, code) in production_lines(source) {
        let t = code.trim();
        if let Some(rest) = t.strip_prefix("pub struct ") {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            current = (!t.ends_with(';')).then_some(name);
            continue;
        }
        if t.starts_with('}') {
            current = None;
            continue;
        }
        if let Some(kind) = &current {
            if t.starts_with("pub font_size:") && !kinds.contains(kind) {
                kinds.push(kind.clone());
            }
        }
    }
    kinds
}

/// The `pub fn <name>_style(..)` builders of `source` that take one of `kinds`.
fn label_part_builders(source: &str, kinds: &[String]) -> Vec<String> {
    production_lines(source)
        .into_iter()
        .filter_map(|(_, code)| {
            let t = code.trim();
            let rest = t.strip_prefix("pub fn ")?;
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let args = rest.split_once('(')?.1;
            let takes_kind = kinds.iter().any(|k| {
                args.contains(&format!("::{k})"))
                    || args.contains(&format!("::{k},"))
                    || args.contains(&format!(": {k})"))
                    || args.contains(&format!(": {k},"))
            });
            (name.ends_with("_style") && takes_kind).then_some(name)
        })
        .collect()
}

#[test]
fn a_label_part_can_be_sized_without_its_body() {
    let kinds = typography_part_kinds(&parts_source());
    let mut offenders = Vec::new();
    for (widget, file, label) in LABEL_HOSTS {
        let source =
            fs::read_to_string(widgets_src().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        if label_part_builders(&source, &kinds).is_empty() {
            offenders.push(format!(
                "{widget}: {label} cannot be sized without the body — `Styled::font_size` \
                 is inherited, so it sizes the body's text too, and no `<part>_style(..)` \
                 builder takes a typography part kind (a part with a `font_size` field; \
                 kinds with one today: {kinds:?})"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} widget(s) lost the label-only type size when their private builder \
         retired onto `Styled::font_size` (w3-21: a typography PART kind, consumed \
         through the widget's label part):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// DISCRIMINATOR CONTROLS
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn the_part_kind_detector_reads_only_a_declared_font_size_field() {
    let parts = "pub struct TextPartStyle {\n    pub font_size: Option<f32>,\n}\n\
                 pub struct SurfaceStyle {\n    pub background: Option<u8>,\n}\n\
                 pub struct Marker;\n\
                 // pub struct Commented {\n//     pub font_size: f32,\n// }\n";
    assert_eq!(
        typography_part_kinds(parts),
        vec!["TextPartStyle".to_string()]
    );
}

#[test]
fn the_builder_detector_needs_a_style_builder_over_that_kind() {
    let kinds = vec!["TextPartStyle".to_string()];
    let widget = "impl W {\n\
                  pub fn label_style(mut self, style: openapp_widget::TextPartStyle) -> Self { self }\n\
                  pub fn panel_style(mut self, style: openapp_widget::SurfaceStyle) -> Self { self }\n\
                  pub fn label_text(mut self, style: openapp_widget::TextPartStyle) -> Self { self }\n\
                  }\n";
    assert_eq!(
        label_part_builders(widget, &kinds),
        vec!["label_style".to_string()]
    );
    assert!(label_part_builders(widget, &[]).is_empty());
}
