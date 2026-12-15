//! U4-10: all five strips use the one keyboard cursor/table.
#![forbid(unsafe_code)]
use syn::visit::{self, Visit};
#[derive(Default)]
struct Arrows(Vec<String>);
impl<'ast> Visit<'ast> for Arrows {
    fn visit_pat(&mut self, node: &'ast syn::Pat) {
        if let syn::Pat::Path(path) = node {
            let parts: Vec<_> = path
                .path
                .segments
                .iter()
                .map(|part| part.ident.to_string())
                .collect();
            if parts.len() > 1
                && parts[parts.len() - 2] == "Key"
                && parts.last().unwrap().starts_with("Arrow")
            {
                self.0.push(parts.last().unwrap().clone());
            }
        }
        visit::visit_pat(self, node);
    }
}

// SEAM-TEST-TAXONOMY: cell=KEYBOARD × L2; kind=source-shape-arm; mechanism=no one-of-N strip keeps a private arrow match and each delegates to RowCursor and RowStep's axis map
#[test]
fn all_strips_delegate_their_arrow_navigation() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut findings = Vec::new();
    for file in [
        "segmented_control/mod.rs",
        "radio.rs",
        "tab_panel.rs",
        "breadcrumb.rs",
        "toolbar.rs",
        "roving_focus.rs",
        "item_choice.rs",
    ] {
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        let syntax = syn::parse_file(&source).unwrap();
        let mut arrows = Arrows::default();
        arrows.visit_file(&syntax);
        if !arrows.0.is_empty() {
            findings.push(format!("{file}: private {:?}", arrows.0));
        }
        let lexed = xtask::walk::lex(&source).expect("source-presence input must lex");
        let code = lexed
            .without_comments()
            .lines()
            .collect::<Vec<_>>()
            .join("\n");
        if matches!(file, "segmented_control/mod.rs" | "radio.rs") {
            if !code.contains("crate::item_choice::ItemChoice for")
                || !code.contains("crate::item_choice::handle(self, ctx, event)")
            {
                findings.push(format!(
                    "{file}: shared choice interaction delegation missing"
                ));
            }
        } else if file == "toolbar.rs" {
            // The toolbar holds the shared roving-focus policy (`roving_focus.rs`,
            // read by this loop too), which binds the one cursor and table.
            if !code.contains("roving: crate::RovingFocus")
                || !code.contains("self.roving.handle(ctx, event)")
            {
                findings.push(format!("{file}: shared roving-focus delegation missing"));
            }
        } else if !code.contains("RowCursor::bind(") || !code.contains("RowStep::for_axis_key(") {
            findings.push(format!("{file}: shared cursor/table missing"));
        }
    }
    assert!(
        findings.is_empty(),
        "[U4-10] private strip navigation: {}",
        findings.join("; ")
    );
}

#[test]
fn arrow_pattern_detector_rejects_private_navigation_including_the_adapter() {
    let source =
        syn::parse_file("fn handle() { match key { Key::ArrowRight => next(), _ => () } }")
            .unwrap();
    let mut arrows = Arrows::default();
    arrows.visit_file(&source);
    assert_eq!(arrows.0, ["ArrowRight"]);
    let source = syn::parse_file("fn handle() { RowStep::for_axis_key(key, axis); }").unwrap();
    let mut arrows = Arrows::default();
    arrows.visit_file(&source);
    assert!(arrows.0.is_empty());
}
