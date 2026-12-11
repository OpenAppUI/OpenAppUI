//! W6-04b1: selection gestures and cursor probes have one substrate/testkit owner.
#![forbid(unsafe_code)]
use crate::rda_source;
use std::path::{Path, PathBuf};
use syn::visit::Visit;
const GESTURES: &[&str] = &[
    "extend_selection_to",
    "select_word_or_line_at",
    "extend_selection_dragging",
];
const CURSORS: &[&str] = &[
    "__test_cursors_signal",
    "__test_add_cursor",
    "__test_clear_secondary_cursors",
    "__test_multi_cursor_type",
];
#[derive(Default)]
struct Definitions {
    names: Vec<(String, usize)>,
    fields: Vec<(String, usize)>,
}
impl<'a> Visit<'a> for Definitions {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if item.ident != "tests" {
            syn::visit::visit_item_mod(self, item);
        }
    }
    fn visit_signature(&mut self, signature: &'a syn::Signature) {
        self.names.push((
            signature.ident.to_string(),
            signature.ident.span().start().line,
        ));
        syn::visit::visit_signature(self, signature);
    }
    fn visit_field(&mut self, field: &'a syn::Field) {
        if let Some(name) = &field.ident {
            self.fields
                .push((name.to_string(), name.span().start().line));
        }
        syn::visit::visit_field(self, field);
    }
}
fn definitions(source: &str) -> Definitions {
    let mut result = Definitions::default();
    result.visit_file(&syn::parse_file(source).expect("valid selection source"));
    result
}
fn source(file: &str) -> (PathBuf, Definitions) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file);
    let parsed = definitions(&rda_source::read_to_string(&path).expect("selection source"));
    (path, parsed)
}
fn assert_retired(files: &[&str], names: &[&str]) {
    let mut hits = Vec::new();
    for file in files {
        let (path, parsed) = source(file);
        for (name, line) in parsed.names {
            if names.contains(&name.as_str()) {
                hits.push(format!("{}:{line}: {name}", path.display()));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "w6-04b1: private selection/probe copies remain:\n{}",
        hits.join("\n")
    );
}
#[test]
fn detector_reads_bodies_and_fields_without_comment_or_test_false_positives() {
    let parsed = definitions("// fn extend_selection_to() {}\nstruct Text { drag_origin: Cell<(usize, usize)> }\nimpl Text { fn extend_selection_to(&self) {} }\n#[cfg(test)] mod tests { fn select_word_or_line_at() {} }");
    assert_eq!(parsed.names, vec![("extend_selection_to".into(), 3)]);
    assert_eq!(parsed.fields, vec![("drag_origin".into(), 2)]);
    assert!(
        definitions("const NOTE: &str = \"fn __test_add_cursor() {}\";")
            .names
            .is_empty()
    );
}
#[test]
fn all_editor_selection_gestures_use_the_substrate() {
    assert_retired(
        &[
            "text_field.rs",
            "text_area.rs",
            "rich_text_field.rs",
            "rich_text_area.rs",
            "code_area.rs",
            "rich_doc_area.rs",
        ],
        GESTURES,
    );
}
#[test]
fn selectable_text_owns_no_separate_multiclick_or_drag_state() {
    let (path, parsed) = source("text.rs");
    let hits: Vec<_> = parsed
        .fields
        .into_iter()
        .filter(|(name, _)| {
            ["dragging", "drag_granularity", "drag_origin"].contains(&name.as_str())
        })
        .map(|(name, line)| format!("{}:{line}: {name}", path.display()))
        .collect();
    assert!(
        hits.is_empty(),
        "w6-04b1: Text's seventh gesture owner remains:\n{}",
        hits.join("\n")
    );
}
#[test]
fn cursor_facts_and_drives_use_the_testkit_probe() {
    assert_retired(
        &[
            "text_field.rs",
            "text_area.rs",
            "rich_text_field.rs",
            "rich_text_area.rs",
            "code_area.rs",
            "rich_doc_area.rs",
        ],
        CURSORS,
    );
}
