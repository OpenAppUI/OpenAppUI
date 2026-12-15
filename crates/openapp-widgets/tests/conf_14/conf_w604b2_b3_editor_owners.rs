//! Selection-all and clipboard architecture arms, executed before migration.
#![forbid(unsafe_code)]
use crate::rda_source;
use std::path::Path;
use syn::visit::Visit;
const EDITORS: &[&str] = &[
    "text_field.rs",
    "text_area.rs",
    "rich_text_field.rs",
    "rich_text_area.rs",
    "code_area.rs",
    "rich_doc_area.rs",
];
#[derive(Default)]
struct Definitions {
    functions: Vec<(String, usize, usize)>,
    structs: Vec<(String, usize)>,
}
impl<'a> Visit<'a> for Definitions {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if item.ident != "tests" {
            syn::visit::visit_item_mod(self, item);
        }
    }
    fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
        self.functions.push((
            item.sig.ident.to_string(),
            item.sig.ident.span().start().line,
            item.block.stmts.len(),
        ));
    }
    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        self.functions.push((
            item.sig.ident.to_string(),
            item.sig.ident.span().start().line,
            item.block.stmts.len(),
        ));
    }
    fn visit_item_struct(&mut self, item: &'a syn::ItemStruct) {
        self.structs
            .push((item.ident.to_string(), item.ident.span().start().line));
    }
}
fn definitions(source: &str) -> Definitions {
    let mut found = Definitions::default();
    found.visit_file(&syn::parse_file(source).expect("valid editor source"));
    found
}
fn source(file: &str) -> Definitions {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file);
    definitions(&rda_source::read_to_string(p).expect("editor source"))
}
fn retired(names: &[&str]) {
    let hits: Vec<_> = EDITORS
        .iter()
        .flat_map(|file| {
            source(file)
                .functions
                .into_iter()
                .filter(|(name, _, _)| names.contains(&name.as_str()))
                .map(move |(name, line, _)| format!("{file}:{line}: {name}"))
        })
        .collect();
    assert!(
        hits.is_empty(),
        "private editor copies remain:\n{}",
        hits.join("\n")
    );
}
#[test]
fn detector_distinguishes_forward_from_body_and_skips_comments_and_inline_tests() {
    let found = definitions("// fn select_all_content() {}\nstruct TextEditCore; impl E { fn select_all(&self) { shared(self) } fn select_all_content(&self) { let x = 1; shared(x); } } #[cfg(test)] mod tests { struct TextEditCore; fn do_copy() {} }");
    assert_eq!(found.structs.len(), 1);
    assert_eq!(found.functions.len(), 2);
    assert_eq!(found.functions[0].2, 1);
    assert_eq!(found.functions[1].2, 2);
}
#[test]
fn b2_select_all_content_is_retired() {
    retired(&["select_all_content"]);
}
#[test]
fn b2_text_edit_core_has_one_shared_home() {
    let hits: Vec<_> = EDITORS
        .iter()
        .flat_map(|file| {
            source(file)
                .structs
                .into_iter()
                .filter(|(name, _)| name == "TextEditCore")
                .map(move |(_, line)| format!("{file}:{line}: TextEditCore"))
        })
        .collect();
    assert!(hits.is_empty(), "private TextEditCore remains: {hits:?}");
}
#[test]
fn b2_only_shared_select_all_has_a_body() {
    let mut bodies = Vec::new();
    for file in EDITORS.iter().copied().chain(["editor/selection.rs"]) {
        for (name, line, statements) in source(file).functions {
            if name == "select_all" && statements > 1 {
                bodies.push(format!("{file}:{line}"));
            }
        }
    }
    assert_eq!(bodies.len(), 1, "select-all copies: {bodies:?}");
    assert!(
        bodies[0].starts_with("editor/selection.rs:"),
        "the common selection owns the algorithm"
    );
}
#[test]
fn b3_private_clipboard_verbs_are_retired() {
    retired(&["do_copy", "do_cut", "do_paste"]);
}
#[test]
fn b3_paste_resolution_has_one_shared_home() {
    retired(&["resolve_paste_content"]);
}
