//! RDA-7b RED: actual split-source forward maps and resolved view input doors.
#![forbid(unsafe_code)]
use super::rda_wave_b_7a_page_stack::{calls, source};
use syn::visit::Visit;
#[derive(Default)]
struct Sites {
    first_lines: Vec<(String, String)>,
    zooms: Vec<(String, String)>,
}
fn sites(source: &str) -> Sites {
    struct Scan<'a> {
        owner: &'a str,
        method: &'a str,
        sites: &'a mut Sites,
    }
    impl<'a> Visit<'a> for Scan<'_> {
        fn visit_expr_method_call(&mut self, item: &'a syn::ExprMethodCall) {
            if item.method=="line_box" && item.args.first().is_some_and(|arg|matches!(arg,syn::Expr::Field(field) if matches!(&field.member,syn::Member::Named(name) if name=="first_line"))) {
                self.sites.first_lines.push((self.owner.into(),self.method.into()));
            }
            if (item.method == "peek" || item.method == "get")
                && matches!(&*item.receiver,syn::Expr::Field(field) if matches!(&field.member,syn::Member::Named(name) if name=="zoom") && matches!(&*field.base,syn::Expr::Path(path) if path.path.is_ident("self")))
            {
                self.sites
                    .zooms
                    .push((self.owner.into(), self.method.into()));
            }
            syn::visit::visit_expr_method_call(self, item);
        }
    }
    let mut found = Sites::default();
    for item in syn::parse_file(source).unwrap().items {
        if let syn::Item::Fn(item) = &item {
            Scan {
                owner: "<module>",
                method: &item.sig.ident.to_string(),
                sites: &mut found,
            }
            .visit_block(&item.block);
            continue;
        }
        let syn::Item::Impl(item) = item else {
            continue;
        };
        let syn::Type::Path(ty) = *item.self_ty else {
            continue;
        };
        let owner = ty.path.segments.last().unwrap().ident.to_string();
        for item in item.items {
            let syn::ImplItem::Fn(item) = item else {
                continue;
            };
            Scan {
                owner: &owner,
                method: &item.sig.ident.to_string(),
                sites: &mut found,
            }
            .visit_block(&item.block);
        }
    }
    found
}
#[test]
fn one_real_first_line_shift_owns_forward_and_inverse_maps() {
    let mut all = sites(&source("src/rich_doc_area/query.rs")).first_lines;
    all.extend(sites(&source("src/rich_doc_area/paint.rs")).first_lines);
    all.extend(sites(&source("src/rich_doc_area/content.rs")).first_lines);
    assert_eq!(all,vec![("PagedSlice".into(),"text_top".into())],"one actual PagedSlice::text_top replaces every forward/inverse/paint/probe first-line shift");
}
#[test]
fn layout_and_paint_use_one_actual_wrap_rule() {
    let query = source("src/rich_doc_area/query.rs");
    assert!(
        calls(&query, "DocQueryCore", "sync_layout").contains("wrap_width"),
        "layout must consume the canonical mode/wrap door"
    );
    assert!(calls(
        &source("src/rich_doc_area/paint.rs"),
        "RichDocArea",
        "paint_document"
    )
    .contains("wrap_width"));
    assert!(
        calls(
            &source("src/rich_doc_area/handle.rs"),
            "RichDocAreaHandle",
            "preedit_wrap_width"
        )
        .contains("wrap_width"),
        "preedit must shape with the same mode/wrap rule"
    );
}
#[test]
fn raw_zoom_reads_live_only_in_the_applied_factor_door() {
    let mut all = Vec::new();
    for file in ["query", "paint", "content", "handle", "editing", "widget"] {
        all.extend(sites(&source(&format!("src/rich_doc_area/{file}.rs"))).zooms);
    }
    assert!(!all.is_empty());
    assert!(
        all.iter().all(
            |(owner, method)| (owner == "DocQueryCore" && method == "applied_zoom")
                // The setter compares the REQUESTED factor with the one it is
                // about to replace (a no-op write keeps the pending scroll
                // anchor); that is the raw signal by definition, not a paint
                // or geometry read of the applied factor.
                || (owner == "RichDocAreaHandle" && method == "set_page_zoom")
        ),
        "raw zoom subscriptions/peeks must share applied_zoom; actual sites {all:?}"
    );
}
#[test]
fn spell_damage_consumes_the_shared_fragment_forward_map() {
    let query = source("src/rich_doc_area/query.rs");
    assert!(
        !calls(&query, "DocViewTransform", "text_rects_to_view").is_empty(),
        "a real transform body must own the forward projection"
    );
    assert!(
        calls(&query, "DocQueryCore", "spell_damage").contains("text_range_to_view")
            && calls(&query, "DocViewTransform", "text_range_to_view")
                .contains("project_text_rect"),
        "damage must use the same forward fragment projection, not another first-line/y/zoom loop"
    );
}
#[test]
fn table_cell_rects_use_the_canonical_entry_projection() {
    let query = source("src/rich_doc_area/query.rs");
    let forward = calls(&query, "DocViewTransform", "entry_rect_to_view");
    assert!(forward.contains("entry_window_origin") && forward.contains("zoom"),
        "atomic entry-local rects must use the existing primary placement and applied scale without a fake paragraph");
    assert!(calls(&query, "DocViewTransform", "entry_rect_to_local").contains("entry_rect_to_view"),
        "widget-local cell geometry must convert the canonical result, not derive page or column offsets again");
}
#[test]
fn projection_detector_ignores_literal_claims_and_retains_named_owners() {
    let fake=sites("// shaped.line_box(slice.first_line);\nimpl Other { fn m(&self){let _=\"self.zoom.peek()\";} }");
    assert!(fake.first_lines.is_empty() && fake.zooms.is_empty());
    let real=sites("impl PagedSlice { fn text_top(&self, shaped:&LaidOutParagraph){shaped.line_box(self.first_line);} } impl DocQueryCore { fn applied_zoom(&self){self.zoom.get();self.zoom.peek();} }");
    assert_eq!(real.first_lines, [("PagedSlice".into(), "text_top".into())]);
    assert_eq!(real.zooms.len(), 2);
    let other=sites("impl Other {fn text_top(&self,shaped:&LaidOutParagraph){shaped.line_box(self.first_line);}}");
    assert_eq!(other.first_lines, [("Other".into(), "text_top".into())]);
}
