//! Executed before c migration: measured native geometry producers and spell copies.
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
struct Functions {
    rows: Vec<(String, usize, usize)>,
    calls: Vec<String>,
}
impl<'a> Visit<'a> for Functions {
    fn visit_expr_call(&mut self, item: &'a syn::ExprCall) {
        if let syn::Expr::Path(path) = &*item.func {
            self.calls.push(
                path.path
                    .segments
                    .iter()
                    .map(|part| part.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::"),
            );
        }
        syn::visit::visit_expr_call(self, item);
    }
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if item.ident != "tests" {
            syn::visit::visit_item_mod(self, item);
        }
    }
    fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
        self.rows.push((
            item.sig.ident.to_string(),
            item.sig.ident.span().start().line,
            item.block.stmts.len(),
        ));
        syn::visit::visit_impl_item_fn(self, item);
    }
    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        self.rows.push((
            item.sig.ident.to_string(),
            item.sig.ident.span().start().line,
            item.block.stmts.len(),
        ));
        syn::visit::visit_item_fn(self, item);
    }
}
fn scan(source: &str) -> Functions {
    let mut f = Functions::default();
    f.visit_file(&syn::parse_file(source).unwrap());
    f
}
fn source(file: &str) -> Functions {
    scan(
        &rda_source::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file))
            .unwrap(),
    )
}
#[test]
fn detector_reports_a_real_private_body_but_not_a_comment() {
    let f = scan("// fn ensure_caret_visible() {}\nimpl E { fn ensure_caret_visible(&self) { let x = 1; reveal(x); } }");
    assert_eq!(f.rows.len(), 1);
    assert_eq!(f.rows[0].2, 2);
    assert_eq!(f.calls, ["reveal"]);
}
#[test]
fn private_reveal_and_scroll_activity_copies_are_retired() {
    let names = [
        "compute_reveal_offset",
        "scroll_caret_into_view",
        "ensure_caret_visible",
        "rearm_scrollbar",
    ];
    let hits: Vec<_> = EDITORS
        .iter()
        .flat_map(|file| {
            source(file)
                .rows
                .into_iter()
                .filter(|(name, _, _)| names.contains(&name.as_str()))
                .map(move |(name, line, _)| format!("{file}:{line}: {name}"))
        })
        .collect();
    assert!(
        hits.is_empty(),
        "private reveal/activity functions remain: {hits:?}"
    );
}
#[test]
fn misspelled_row_resolution_has_one_shared_home() {
    let hits: Vec<_> = EDITORS
        .iter()
        .flat_map(|file| {
            source(file)
                .rows
                .into_iter()
                .filter(|(name, _, _)| name == "misspelled_rows_at")
                .map(move |(_, line, _)| format!("{file}:{line}"))
        })
        .collect();
    assert!(hits.is_empty(), "private spell row copies remain: {hits:?}");
    let shared = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/editor/spell.rs");
    assert!(shared.exists(), "shared spell owner absent");
    assert_eq!(
        scan(&rda_source::read_to_string(shared).unwrap())
            .rows
            .iter()
            .filter(|(name, _, _)| name == "misspelled_rows_at")
            .count(),
        1
    );
}
#[test]
fn spell_configuration_builders_are_forwards() {
    let hits: Vec<_> = EDITORS
        .iter()
        .flat_map(|file| {
            source(file)
                .rows
                .into_iter()
                .filter(|(name, _, statements)| name == "spellcheck" && *statements > 1)
                .map(move |(_, line, _)| format!("{file}:{line}"))
        })
        .collect();
    assert!(hits.is_empty(), "spell builder bodies remain: {hits:?}");
}
#[test]
fn spell_store_probe_door_is_owned_by_the_testkit() {
    let hits: Vec<_> = EDITORS
        .iter()
        .flat_map(|file| {
            source(file)
                .rows
                .into_iter()
                .filter(|(name, _, _)| name == "install_spell_store_for_test")
                .map(move |(_, line, _)| format!("{file}:{line}"))
        })
        .collect();
    assert!(
        hits.is_empty(),
        "editor-local spell test doors remain: {hits:?}"
    );
}
/// A layer declaration must be an actual argument of the shared painter call;
/// comments, another layer, or a constructor with no painter do not count.
fn declares_preedit_layer(source: &str) -> bool {
    struct Calls(bool);
    impl<'ast> Visit<'ast> for Calls {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if matches!(call.func.as_ref(), syn::Expr::Path(path) if path.path.segments.last().is_some_and(|segment|segment.ident=="paint_editing_layers"))
            {
                self.0 |= call.args.iter().any(|arg| matches!(arg, syn::Expr::Call(layer)
                    if matches!(layer.func.as_ref(), syn::Expr::Path(path) if path.path.segments.iter().any(|segment|segment.ident=="EditingLayer") && path.path.segments.last().is_some_and(|segment|segment.ident=="Preedit"))));
            }
            syn::visit::visit_expr_call(self, call);
        }
    }
    let mut calls = Calls(false);
    for item in syn::parse_file(source).unwrap().items {
        if let syn::Item::Fn(function) = item
            && function.sig.ident == "paint_content"
        {
            calls.visit_block(&function.block);
        }
    }
    calls.0
}
#[test]
fn preedit_layer_detector_requires_the_real_shared_content_owner() {
    assert!(declares_preedit_layer("fn paint_content() { super::paint_editing_layers(ctx, super::EditingLayer::Preedit(p,o,r,c)); }"));
    for source in [
        "fn paint_content() { /* super::paint_editing_layers(ctx, super::EditingLayer::Preedit(p,o,r,c)); */ }",
        "fn other() { super::paint_editing_layers(ctx, super::EditingLayer::Preedit(p,o,r,c)); }",
        "fn paint_content() { super::paint_editing_layers(ctx, super::EditingLayer::Spelling(p,o,r,c)); }",
        "fn paint_content() { super::EditingLayer::Preedit(p,o,r,c); }",
    ] {assert!(!declares_preedit_layer(source));}
}
#[test]
fn all_six_editors_use_the_shared_preedit_underline() {
    assert!(source("editor/mod.rs")
        .calls
        .iter()
        .any(|call| call.ends_with("preedit_underline::paint_preedit_underline")));
    let painter = rda_source::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/editor/paint.rs"),
    )
    .unwrap();
    assert!(
        declares_preedit_layer(&painter),
        "shared content must dispatch its actual preedit layer"
    );
    for file in EDITORS {
        let calls = source(file).calls;
        let expected = if matches!(
            *file,
            "text_field.rs" | "text_area.rs" | "rich_text_field.rs" | "rich_text_area.rs"
        ) {
            "editor::paint::paint_content"
        } else {
            "editor::paint_editing_layers"
        };
        assert!(
            calls.iter().any(|call| call.ends_with(expected)),
            "{file}: editor no longer reaches the shared preedit painter"
        );
    }
}

#[test]
fn closing_six_editor_body_census_names_every_remaining_large_native_body() {
    use syn::spanned::Spanned;
    let mut rows = Vec::new();
    for file in EDITORS {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file);
        let tree = syn::parse_file(&rda_source::read_to_string(path).unwrap()).unwrap();
        let mut found = Vec::new();
        for item in tree.items {
            if let syn::Item::Impl(item) = item {
                for member in item.items {
                    if let syn::ImplItem::Fn(method) = member {
                        let name = method.sig.ident.to_string();
                        if !(name == "paint"
                            || name.starts_with("paint_")
                            || name.starts_with("handle_")
                            || (name == "handle" && method.sig.inputs.len() >= 2))
                        {
                            continue;
                        }
                        let span = method.block.span();
                        let start = span.start().line;
                        let end = span.end().line;
                        found.push(name.clone());
                        rows.push(serde_json::json!({"file":file,"body":name,"start":start,"end":end,"lines":end-start+1,"follow_up":if end-start+1>150 {Some("w3-28 native body extraction")} else {None}}));
                    }
                }
            }
        }
        assert!(
            found.contains(&"paint".to_owned()),
            "{file}: actual native paint body measured"
        );
        assert!(
            found.contains(&"handle_inner".to_owned()) || found.contains(&"handle".to_owned()),
            "{file}: actual native dispatch body measured"
        );
    }
    let output = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/style-axes-evidence/codex-batch6/w6-04c/body-census.json");
    std::fs::create_dir_all(output.parent().unwrap()).unwrap();
    std::fs::write(output, serde_json::to_string_pretty(&rows).unwrap() + "\n").unwrap();
}
