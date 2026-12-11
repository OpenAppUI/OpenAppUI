//! RDA-2c RED-first: immutable prepared content has its own render home.
#![forbid(unsafe_code)]
use super::rda_wave_b_7a_page_stack::{calls, source};
use std::collections::BTreeSet;
use syn::visit::Visit;
fn content() -> String {
    // Absence is the measured architectural gap, not an I/O setup failure.
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/rich_doc_area/content.rs");
    std::fs::read_to_string(path).unwrap_or_default()
}
fn methods(text: &str, owner: &str) -> BTreeSet<String> {
    syn::parse_file(text)
        .unwrap()
        .items
        .into_iter()
        .filter_map(|item| {
            let syn::Item::Impl(item) = item else {
                return None;
            };
            if item.trait_.is_some() {
                return None;
            }
            let syn::Type::Path(ty) = *item.self_ty else {
                return None;
            };
            if ty.path.segments.last()?.ident != owner {
                return None;
            }
            Some(
                item.items
                    .into_iter()
                    .filter_map(|item| {
                        if let syn::ImplItem::Fn(item) = item {
                            Some(item.sig.ident.to_string())
                        } else {
                            None
                        }
                    })
                    .collect::<BTreeSet<_>>(),
            )
        })
        .flatten()
        .collect()
}
fn snapshot_types(text: &str) -> Option<BTreeSet<String>> {
    #[derive(Default)]
    struct Types(BTreeSet<String>);
    impl<'a> Visit<'a> for Types {
        fn visit_type_path(&mut self, item: &'a syn::TypePath) {
            self.0
                .extend(item.path.segments.iter().map(|s| s.ident.to_string()));
            syn::visit::visit_type_path(self, item);
        }
        fn visit_type_reference(&mut self, item: &'a syn::TypeReference) {
            self.0.insert("borrowed-reference".into());
            syn::visit::visit_type_reference(self, item);
        }
    }
    let file = syn::parse_file(text).unwrap();
    let carrier = file.items.iter().find_map(|item| {
        if let syn::Item::Struct(item) = item {
            (item.ident == "DocContentSnapshot").then_some(item)
        } else {
            None
        }
    })?;
    let mut found = Types::default();
    found.visit_fields(&carrier.fields);
    // Follow local carriers/aliases so a mutable owner cannot be hidden behind
    // a renamed snapshot field type. Library immutable layout values stay leaves.
    loop {
        let before = found.0.clone();
        for item in &file.items {
            match item {
                syn::Item::Struct(item) if before.contains(&item.ident.to_string()) => {
                    found.visit_fields(&item.fields)
                }
                syn::Item::Type(item) if before.contains(&item.ident.to_string()) => {
                    found.visit_type(&item.ty)
                }
                _ => {}
            }
        }
        if before == found.0 {
            break;
        }
    }
    Some(found.0)
}
#[test]
fn snapshot_owns_prepared_values_without_a_live_editor_or_reactive_model() {
    let types = snapshot_types(&content())
        .expect("missing owned DocContentSnapshot prepared-content carrier");
    for required in ["BlockLayout", "PageSetup"] {
        assert!(
            types.contains(required),
            "snapshot must own actual {required}"
        );
    }
    assert!(
        types.contains("PageAssignment") || types.contains("DocPageLayout"),
        "snapshot owns actual immutable prepared page assignments"
    );
    for forbidden in [
        "RichDocArea",
        "RichDocAreaHandle",
        "DocQueryCore",
        "SharedRichDocModel",
        "DocLayoutIndex",
        "Signal",
        "ReadSignal",
        "RefCell",
        "WidgetId",
        "GeometryBounds",
        "borrowed-reference",
    ] {
        assert!(
            !types.contains(forbidden),
            "snapshot retains forbidden live owner {forbidden}"
        );
    }
}
fn fragment_glyphs(text: &str) -> usize {
    #[derive(Default)]
    struct Calls(usize);
    impl<'a> Visit<'a> for Calls {
        fn visit_expr_method_call(&mut self, item: &'a syn::ExprMethodCall) {
            if item.method == "draw_paragraph" && item.args.first().is_some_and(|arg| matches!(arg, syn::Expr::Path(path) if path.path.is_ident("glyph_shaped"))) { self.0 += 1; }
            syn::visit::visit_expr_method_call(self, item);
        }
    }
    let mut found = Calls::default();
    for item in syn::parse_file(text).unwrap().items {
        if let syn::Item::Fn(item) = item {
            if item.sig.ident == "paint_fragment_content" {
                found.visit_block(&item.block);
            }
        }
    }
    found.0
}
#[test]
fn content_bodies_are_free_functions_outside_the_widget_implementation() {
    let content = content();
    assert_eq!(
        fragment_glyphs(&content),
        1,
        "the actual glyph-drawing fragment receiver belongs to the independent content module"
    );
    let paint = methods(&source("src/rich_doc_area/paint.rs"), "RichDocArea");
    for retired in [
        "paint_paged_slice_content",
        "paint_atomic_content",
        "paint_inline_object_content",
    ] {
        assert!(
            !paint.contains(retired),
            "widget still owns associated content body {retired}"
        );
    }
    assert!(methods(&content, "RichDocArea").is_empty());
}
#[test]
fn page_replay_consumes_the_independent_prepared_content_view() {
    let query = source("src/rich_doc_area/query.rs");
    assert!(
        calls(&query, "DocQueryCore", "paint_page").contains("paint_page"),
        "live replay must invoke the independent prepared content view, not a RichDocArea associated renderer"
    );
    assert!(
        methods(&content(), "DocContentSnapshot").contains("from_prepared"),
        "snapshot construction starts from model and independently prepared layout values"
    );
}
#[test]
fn snapshot_detectors_preserve_lexical_and_owner_controls() {
    let fake = "// struct DocContentSnapshot{model:SharedRichDocModel}\nfn f(){let _=\"DocContentSnapshot BlockLayout DocPageLayout\";} struct Other{model:SharedRichDocModel} impl Other{fn from_prepared(){}}";
    assert!(snapshot_types(fake).is_none());
    assert_eq!(fragment_glyphs("fn paint_fragment_content(){let _=\"draw_paragraph(glyph_shaped,origin)\";} impl Other{fn paint_fragment_content(){ctx.painter.draw_paragraph(glyph_shaped,origin);}}"),0);
    assert_eq!(
        fragment_glyphs(
            "fn paint_fragment_content(){ctx.painter.draw_paragraph(glyph_shaped,origin);}"
        ),
        1
    );
    assert!(methods(fake, "DocContentSnapshot").is_empty());
    let direct = snapshot_types(
        "struct DocContentSnapshot{entries:Vec<BlockLayout>,pages:DocPageLayout,setup:PageSetup}",
    )
    .unwrap();
    assert!(direct.contains("BlockLayout") && direct.contains("DocPageLayout"));
    let hidden=snapshot_types("type Hidden=RefCell<SharedRichDocModel>;struct Storage{model:Hidden}struct DocContentSnapshot{data:Storage}").unwrap();
    assert!(hidden.contains("RefCell") && hidden.contains("SharedRichDocModel"));
    assert!(
        snapshot_types("struct DocContentSnapshot<'a>{data:&'a BlockLayout}")
            .unwrap()
            .contains("borrowed-reference")
    );
}
