//! F1a-1 original source witnesses: regions belong to one native model/history.
//! Public region API and geometry choices remain at their owner plan gate.
use std::collections::{BTreeMap, BTreeSet};
use syn::visit::Visit;

#[derive(Default)]
struct Types {
    fields: BTreeMap<String, Vec<syn::Type>>,
    aliases: BTreeMap<String, syn::Type>,
}

fn conditional(attrs: &[syn::Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
}

impl Types {
    fn collect(&mut self, items: &[syn::Item]) {
        for item in items {
            match item {
                syn::Item::Struct(s) if !conditional(&s.attrs) => {
                    self.fields.insert(
                        s.ident.to_string(),
                        s.fields
                            .iter()
                            .filter(|f| !conditional(&f.attrs))
                            .map(|f| f.ty.clone())
                            .collect(),
                    );
                }
                syn::Item::Enum(e) if !conditional(&e.attrs) => {
                    self.fields.insert(
                        e.ident.to_string(),
                        e.variants
                            .iter()
                            .filter(|v| !conditional(&v.attrs))
                            .flat_map(|v| v.fields.iter())
                            .filter(|f| !conditional(&f.attrs))
                            .map(|f| f.ty.clone())
                            .collect(),
                    );
                }
                syn::Item::Type(t) if !conditional(&t.attrs) => {
                    self.aliases.insert(t.ident.to_string(), (*t.ty).clone());
                }
                syn::Item::Mod(m) if !conditional(&m.attrs) => {
                    if let Some((_, items)) = &m.content {
                        self.collect(items);
                    }
                }
                _ => {}
            }
        }
    }

    // (contains native paragraph content, all carrier paths have value ownership).
    // Stop at DocParagraph: its existing StyledString/object payload internals
    // retain their own native ownership contract and are not another region store.
    fn ownership(&self, ty: &syn::Type, seen: &mut BTreeSet<String>) -> (bool, bool) {
        let fold =
            |parts: Vec<(bool, bool)>| (parts.iter().any(|p| p.0), parts.iter().all(|p| p.1));
        match ty {
            syn::Type::Path(p) => {
                let Some(last) = p.path.segments.last() else {
                    return (false, false);
                };
                let name = last.ident.to_string();
                // A scoped receipt's Rc<()> contains no paragraph data and
                // cannot share live region content. Only this empty identity
                // marker is neutral; Rc<DocParagraph/DocRegions> still refuses.
                if name == "Rc"
                    && let syn::PathArguments::AngleBracketed(args) = &last.arguments
                    && args.args.len() == 1
                    && matches!(args.args.first(), Some(syn::GenericArgument::Type(syn::Type::Tuple(unit))) if unit.elems.is_empty())
                {
                    return (false, true);
                }
                if matches!(
                    name.as_str(),
                    "Rc" | "Arc"
                        | "Weak"
                        | "RefCell"
                        | "Cell"
                        | "Signal"
                        | "SharedRichDocModel"
                        | "PageAssignment"
                        | "PagedSlice"
                ) {
                    return (false, false);
                }
                if name == "DocParagraph" {
                    return (true, true);
                }
                if matches!(
                    name.as_str(),
                    "Vec" | "Option" | "Box" | "BTreeMap" | "HashMap"
                ) {
                    let syn::PathArguments::AngleBracketed(args) = &last.arguments else {
                        return (false, false);
                    };
                    return fold(
                        args.args
                            .iter()
                            .filter_map(|arg| match arg {
                                syn::GenericArgument::Type(t) => Some(self.ownership(t, seen)),
                                _ => None,
                            })
                            .collect(),
                    );
                }
                if !seen.insert(name.clone()) {
                    return (false, true);
                }
                let out = if let Some(alias) = self.aliases.get(&name) {
                    self.ownership(alias, seen)
                } else if let Some(fields) = self.fields.get(&name) {
                    fold(
                        fields
                            .iter()
                            .map(|field| self.ownership(field, seen))
                            .collect(),
                    )
                } else {
                    (false, true)
                };
                seen.remove(&name);
                out
            }
            syn::Type::Tuple(t) => {
                fold(t.elems.iter().map(|ty| self.ownership(ty, seen)).collect())
            }
            syn::Type::Array(a) => self.ownership(&a.elem, seen),
            syn::Type::Paren(p) => self.ownership(&p.elem, seen),
            syn::Type::Group(g) => self.ownership(&g.elem, seen),
            syn::Type::Reference(_) | syn::Type::Ptr(_) => (false, false),
            _ => (false, true),
        }
    }
}

fn owns_region_paragraphs(root: &syn::File, child: &syn::File) -> bool {
    let Some(model) = root.items.iter().find_map(|item| match item {
        syn::Item::Struct(s) if s.ident == "RichDocModel" && !conditional(&s.attrs) => Some(s),
        _ => None,
    }) else {
        return false;
    };
    let Some(regions) = model
        .fields
        .iter()
        .find(|f| !conditional(&f.attrs) && f.ident.as_ref().is_some_and(|id| id == "regions"))
    else {
        return false;
    };
    let mut types = Types::default();
    types.collect(&root.items);
    types.collect(&child.items);
    types.ownership(&regions.ty, &mut BTreeSet::new()) == (true, true)
}

fn region_field(expr: &syn::Expr, owner: &str) -> bool {
    let syn::Expr::Field(field) = expr else {
        return false;
    };
    let syn::Member::Named(name) = &field.member else {
        return false;
    };
    let syn::Expr::Path(base) = field.base.as_ref() else {
        return false;
    };
    name == "regions" && base.path.is_ident(owner)
}

fn reads_snapshot_regions(expr: &syn::Expr) -> bool {
    struct Read(bool);
    impl<'ast> Visit<'ast> for Read {
        fn visit_expr(&mut self, expr: &'ast syn::Expr) {
            self.0 |= region_field(expr, "snapshot");
            syn::visit::visit_expr(self, expr);
        }
    }
    let mut read = Read(false);
    read.visit_expr(expr);
    read.0
}

fn restores_regions(root: &syn::File) -> bool {
    struct Restore(bool);
    impl<'ast> Visit<'ast> for Restore {
        fn visit_expr_assign(&mut self, expr: &'ast syn::ExprAssign) {
            self.0 |= region_field(&expr.left, "self") && reads_snapshot_regions(&expr.right);
            syn::visit::visit_expr_assign(self, expr);
        }
        fn visit_expr_method_call(&mut self, expr: &'ast syn::ExprMethodCall) {
            self.0 |= region_field(&expr.receiver, "self")
                && matches!(
                    expr.method.to_string().as_str(),
                    "restore_from" | "clone_from" | "restore"
                )
                && expr.args.iter().any(reads_snapshot_regions);
            syn::visit::visit_expr_method_call(self, expr);
        }
    }
    root.items.iter().any(|item| {
        let syn::Item::Impl(imp) = item else {
            return false;
        };
        if conditional(&imp.attrs) {
            return false;
        }
        let syn::Type::Path(owner) = imp.self_ty.as_ref() else {
            return false;
        };
        if owner
            .path
            .segments
            .last()
            .is_none_or(|s| s.ident != "RichDocModel")
        {
            return false;
        }
        imp.items.iter().any(|item| {
            let syn::ImplItem::Fn(method) = item else {
                return false;
            };
            if method.sig.ident != "restore" || conditional(&method.attrs) {
                return false;
            }
            let mut visitor = Restore(false);
            visitor.visit_block(&method.block);
            visitor.0
        })
    })
}

fn actual_sources() -> (syn::File, syn::File) {
    let root = syn::parse_file(include_str!("../../../openapp-text/src/rich_doc.rs"))
        .expect("actual native model source must parse");
    let declares_child = root.items.iter().any(|item| {
        matches!(item,
        syn::Item::Mod(m) if m.ident == "regions" && m.content.is_none() && !conditional(&m.attrs))
    });
    let child = if declares_child {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../openapp-text/src/rich_doc/regions.rs");
        syn::parse_file(&std::fs::read_to_string(path).expect("declared region module must exist"))
            .expect("declared region source must parse")
    } else {
        syn::parse_file("").unwrap()
    };
    (root, child)
}

#[test]
fn document_model_owns_region_paragraph_content() {
    let (root, child) = actual_sources();
    assert!(owns_region_paragraphs(&root, &child),
        "F1a: RichDocModel must own shared native region paragraph content; no live region owner exists at the verified pre-feature source");
}

#[test]
fn native_snapshot_restore_restores_region_content() {
    let (root, _) = actual_sources();
    assert!(restores_regions(&root),
        "F1a: RichDocModel::restore must restore its region content from the native snapshot, through the same document/history owner");
}

#[test]
fn region_source_detectors_reject_placebos() {
    let parse = |source: &str| syn::parse_file(source).expect("detector fixture syntax");
    let child = parse("struct DocRegion { paragraphs: Vec<DocParagraph> } struct DocRegions { entries: Vec<DocRegion> }");
    for field in ["DocRegions", "Box<DocRegions>", "Alias"] {
        let source = format!("type Alias = DocRegions; struct RichDocModel {{ regions: {field} }}");
        assert!(
            owns_region_paragraphs(&parse(&source), &child),
            "owned field {field}"
        );
    }
    let model = parse("struct RichDocModel { regions: DocRegions }");
    let token_only = parse("struct DocRegion { identity: Rc<()>, paragraphs: Vec<DocParagraph> } struct DocRegions { entries: Vec<DocRegion> }");
    assert!(
        owns_region_paragraphs(&model, &token_only),
        "empty identity cannot carry or alias paragraph data"
    );
    for carrier in [
        "Rc<DocParagraph>",
        "Rc<Vec<DocParagraph>>",
        "RefCell<Vec<DocParagraph>>",
    ] {
        let shared = parse(&format!("struct DocRegion {{ identity: Rc<()>, paragraphs: {carrier} }} struct DocRegions {{ entries: Vec<DocRegion> }}"));
        assert!(
            !owns_region_paragraphs(&model, &shared),
            "actual shared content carrier must still refuse: {carrier}"
        );
    }
    for source in [
        "// regions: DocRegions\nstruct RichDocModel { blocks: Vec<DocParagraph> }",
        "struct RichDocModel { blocks: Vec<DocParagraph> } fn dead() -> DocRegions { panic!() }",
        "struct Widget { regions: DocRegions } struct RichDocModel { blocks: Vec<DocParagraph> }",
        "struct RichDocModel { regions: Rc<DocRegions> }",
        "type Alias = RefCell<DocRegions>; struct RichDocModel { regions: Alias }",
        "struct RichDocModel { regions: &'static DocRegions }",
        "struct RichDocModel { #[cfg(test)] regions: DocRegions }",
        "struct RichDocModel { blocks: Vec<DocParagraph> } const TEXT: &str = \"regions: DocRegions\";",
    ] {
        assert!(!owns_region_paragraphs(&parse(source), &child), "placebo: {source}");
    }
    for body in [
        "self.regions = snapshot.regions.clone();",
        "self.regions.restore_from(&snapshot.regions);",
    ] {
        let source =
            format!("impl RichDocModel {{ fn restore(&mut self, snapshot: &Self) {{ {body} }} }}");
        assert!(restores_regions(&parse(&source)), "real restore: {body}");
    }
    for source in [
        "impl RichDocModel { fn restore(&mut self, snapshot: &Self) { let _ = &self.regions; let _ = &snapshot.regions; } }",
        "impl Other { fn restore(&mut self, snapshot: &Self) { self.regions = snapshot.regions.clone(); } }",
        "impl RichDocModel { fn unrelated(&mut self, snapshot: &Self) { self.regions = snapshot.regions.clone(); } }",
        "impl RichDocModel { fn restore(&mut self, snapshot: &Self) { self.regions.fake(&snapshot.regions); } }",
        "impl RichDocModel { fn restore(&mut self, snapshot: &Self) { let s = \"self.regions = snapshot.regions\"; } }",
    ] {
        assert!(!restores_regions(&parse(source)), "restore placebo: {source}");
    }
}

// With-fix native model acceptance; signatures are in the reviewed stage card.
use openapp_text::{
    BytePos, DocCaret, PageRegionBinding, PageRegionRole, PageRegionSettings, ParagraphProps,
    RegionError, RegionId, RegionParagraphContent, RichDocModel, RichStyle, SharedRichDocModel,
    SnapshotSource, StyledString, StyledTextModel as _, TextAlign,
};
fn region_doc() -> RichDocModel {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "body");
    doc
}
fn region_text(text: &str) -> Vec<RegionParagraphContent> {
    vec![RegionParagraphContent::default()
        .with_text(StyledString::with_text(text, RichStyle::plain()))
        .with_props(ParagraphProps::default())]
}
fn region_binding(id: RegionId) -> PageRegionBinding {
    PageRegionBinding::new(id)
}
fn region_value(doc: &RichDocModel, id: RegionId) -> String {
    doc.region(id)
        .unwrap()
        .paragraphs()
        .iter()
        .map(|p| p.text().as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
#[test]
fn shared_source_binds_header_and_footer_without_copying_body_or_region() {
    let mut doc = region_doc();
    let body = doc.block(0).id();
    let setup = doc.page_setup();
    let id = doc.create_region(region_text("Company")).unwrap();
    assert!(doc
        .set_page_region(PageRegionRole::Header, Some(region_binding(id)))
        .unwrap());
    assert!(doc
        .set_page_region(PageRegionRole::Footer, Some(region_binding(id)))
        .unwrap());
    assert_eq!(doc.page_region(PageRegionRole::Header).unwrap().region, id);
    assert_eq!(doc.page_region(PageRegionRole::Footer).unwrap().region, id);
    assert_eq!(region_value(&doc, id), "Company");
    assert_eq!(doc.region(id).unwrap().id(), id);
    assert_eq!(doc.full_text(), "body");
    assert_eq!(doc.block(0).id(), body);
    assert_eq!(doc.page_setup(), setup);
    assert_ne!(doc.region(id).unwrap().paragraphs()[0].id(), body);
}
#[test]
fn unbound_regions_and_empty_content_keep_one_native_empty_paragraph() {
    let mut doc = region_doc();
    assert_eq!(doc.page_region(PageRegionRole::Header), None);
    assert_eq!(doc.page_region(PageRegionRole::Footer), None);
    let id = doc.create_region(Vec::new()).unwrap();
    let region = doc.region(id).unwrap();
    assert_eq!(region.paragraphs().len(), 1);
    assert_eq!(region.paragraphs()[0].text().as_str(), "");
    assert_eq!(region.paragraphs()[0].props(), ParagraphProps::default());
    assert_eq!(doc.page_region(PageRegionRole::Header), None);
}
#[test]
fn native_region_paragraphs_preserve_styles_properties_and_object_identity() {
    let mut doc = region_doc();
    let mut style = RichStyle::plain();
    style.bold = true;
    let mut text = StyledString::with_text("Title", style);
    let payload: std::rc::Rc<dyn std::any::Any> = std::rc::Rc::new("opaque payload");
    let object = text.insert_object(BytePos(5), payload.clone());
    let props = ParagraphProps::default().with_align(TextAlign::End);
    let id = doc
        .create_region(vec![RegionParagraphContent::default()
            .with_text(text)
            .with_props(props)])
        .unwrap();
    let para = &doc.region(id).unwrap().paragraphs()[0];
    assert_eq!(para.props(), props);
    assert!(
        para.text()
            .runs_in(BytePos(0)..BytePos(5))
            .next()
            .unwrap()
            .1
            .bold
    );
    assert!(std::rc::Rc::ptr_eq(
        &para.text().object_payload(object).unwrap(),
        &payload
    ));
}
#[test]
fn opaque_content_replacement_preserves_source_and_bindings_but_mints_paragraphs() {
    let mut doc = region_doc();
    let id = doc.create_region(region_text("old")).unwrap();
    doc.set_page_region(PageRegionRole::Header, Some(region_binding(id)))
        .unwrap();
    let old = doc.region(id).unwrap().paragraphs()[0].id();
    let version = doc.version();
    let mut content = region_text("new");
    content.extend(region_text("second"));
    doc.replace_region_content(id, content).unwrap();
    assert_eq!(doc.version(), version + 1);
    assert_eq!(region_value(&doc, id), "new\nsecond");
    assert_eq!(
        doc.page_region(PageRegionRole::Header),
        Some(region_binding(id))
    );
    let paragraphs = doc.region(id).unwrap().paragraphs();
    assert_ne!(paragraphs[0].id(), old);
    assert_ne!(paragraphs[0].id(), paragraphs[1].id());
    assert_eq!(doc.full_text(), "body");
}
#[test]
fn removal_clears_every_binding_in_one_mutation_and_missing_removal_is_silent() {
    let mut doc = region_doc();
    let id = doc.create_region(region_text("shared")).unwrap();
    for role in [PageRegionRole::Header, PageRegionRole::Footer] {
        doc.set_page_region(role, Some(region_binding(id))).unwrap();
    }
    let version = doc.version();
    assert!(doc.remove_region(id));
    assert_eq!(doc.version(), version + 1);
    assert!(doc.region(id).is_none());
    assert_eq!(doc.page_region(PageRegionRole::Header), None);
    assert_eq!(doc.page_region(PageRegionRole::Footer), None);
    let version = doc.version();
    assert!(!doc.remove_region(id));
    assert_eq!(doc.version(), version);
}
#[test]
fn invalid_settings_reject_atomically_and_leave_authored_geometry_unchanged() {
    let mut doc = region_doc();
    let id = doc.create_region(region_text("header")).unwrap();
    let setup = doc.page_setup();
    let version = doc.version();
    for (edge_distance, body_gap) in [
        (f32::NAN, 0.0),
        (f32::INFINITY, 0.0),
        (f32::NEG_INFINITY, 0.0),
        (-1.0, 0.0),
        (0.0, -1.0),
        (0.0, f32::NAN),
        (0.0, f32::INFINITY),
        (f32::MAX, f32::MAX),
    ] {
        let binding = PageRegionBinding::new(id).with_settings(
            PageRegionSettings::default()
                .with_edge_distance(edge_distance)
                .with_body_gap(body_gap),
        );
        assert_eq!(
            doc.set_page_region(PageRegionRole::Header, Some(binding)),
            Err(RegionError::InvalidSettings)
        );
        assert_eq!(doc.version(), version);
        assert_eq!(doc.page_region(PageRegionRole::Header), None);
        assert_eq!(doc.page_setup(), setup);
    }
}
#[test]
fn missing_source_rejects_before_revision_or_paragraph_identity_allocation() {
    let mut doc = region_doc();
    let id = doc.create_region(region_text("removed")).unwrap();
    let last = doc.region(id).unwrap().paragraphs()[0].id();
    assert!(doc.remove_region(id));
    let version = doc.version();
    assert_eq!(
        doc.replace_region_content(id, region_text("rejected")),
        Err(RegionError::UnknownRegion)
    );
    assert_eq!(
        doc.set_page_region(PageRegionRole::Header, Some(region_binding(id))),
        Err(RegionError::UnknownRegion)
    );
    assert_eq!(doc.version(), version);
    let next = doc.create_region(region_text("next")).unwrap();
    assert_eq!(
        doc.region(next).unwrap().paragraphs()[0].id().raw(),
        last.raw() + 1
    );
    assert!(next.get() > id.get());
}
#[test]
fn identical_binding_and_absent_unbinding_are_version_silent() {
    let mut doc = region_doc();
    let id = doc.create_region(region_text("header")).unwrap();
    let binding = region_binding(id);
    assert_eq!(binding.settings.edge_distance, 36.0);
    assert_eq!(binding.settings.body_gap, 12.0);
    assert!(doc
        .set_page_region(PageRegionRole::Header, Some(binding))
        .unwrap());
    let version = doc.version();
    assert!(!doc
        .set_page_region(PageRegionRole::Header, Some(binding))
        .unwrap());
    assert_eq!(doc.version(), version);
    assert!(doc.set_page_region(PageRegionRole::Header, None).unwrap());
    let version = doc.version();
    assert!(!doc.set_page_region(PageRegionRole::Header, None).unwrap());
    assert_eq!(doc.version(), version);
}
#[test]
fn bindings_can_share_content_with_distinct_header_and_footer_settings() {
    let mut doc = region_doc();
    let id = doc.create_region(region_text("shared")).unwrap();
    let header = region_binding(id);
    let footer = PageRegionBinding::new(id).with_settings(
        PageRegionSettings::default()
            .with_edge_distance(24.0)
            .with_body_gap(8.0),
    );
    doc.set_page_region(PageRegionRole::Header, Some(header))
        .unwrap();
    doc.set_page_region(PageRegionRole::Footer, Some(footer))
        .unwrap();
    assert_eq!(doc.page_region(PageRegionRole::Header), Some(header));
    assert_eq!(doc.page_region(PageRegionRole::Footer), Some(footer));
    doc.replace_region_content(id, region_text("updated once"))
        .unwrap();
    assert_eq!(region_value(&doc, id), "updated once");
}
#[test]
fn finite_positive_exhausting_settings_remain_native_state_for_typed_layout_failure() {
    let mut doc = region_doc();
    let id = doc.create_region(region_text("header")).unwrap();
    let setup = doc.page_setup();
    let binding = PageRegionBinding::new(id).with_settings(
        PageRegionSettings::default()
            .with_edge_distance(10000.0)
            .with_body_gap(10000.0),
    );
    assert!(doc
        .set_page_region(PageRegionRole::Header, Some(binding))
        .unwrap());
    assert_eq!(doc.page_region(PageRegionRole::Header), Some(binding));
    assert_eq!(doc.page_setup(), setup);
    assert_eq!(region_value(&doc, id), "header"); // F1a-2 must report NoUsableBody; no clipping/geometry claim here.
}
#[test]
fn snapshot_restores_source_bindings_and_both_native_identity_highwaters() {
    let mut doc = region_doc();
    let id = doc.create_region(region_text("original")).unwrap();
    doc.set_page_region(PageRegionRole::Header, Some(region_binding(id)))
        .unwrap();
    let snapshot = doc.clone();
    let future = doc.create_region(region_text("future")).unwrap();
    let future_block = doc.region(future).unwrap().paragraphs()[0].id();
    doc.replace_region_content(id, region_text("changed"))
        .unwrap();
    let changed_version = doc.region(id).unwrap().paragraphs()[0].version();
    assert!(doc.remove_region(id));
    doc.restore(&snapshot);
    assert_eq!(region_value(&doc, id), "original");
    assert_eq!(
        doc.page_region(PageRegionRole::Header),
        Some(region_binding(id))
    );
    assert!(doc.region(future).is_none());
    assert!(doc.region(id).unwrap().paragraphs()[0].version() > changed_version);
    let next = doc.create_region(region_text("next")).unwrap();
    assert!(next.get() > future.get());
    assert!(doc.region(next).unwrap().paragraphs()[0].id().raw() > future_block.raw());
}
#[test]
fn native_undo_redo_restores_same_source_and_binding_after_removal() {
    let mut doc = region_doc();
    let id = doc.create_region(region_text("header")).unwrap();
    doc.set_page_region(PageRegionRole::Header, Some(region_binding(id)))
        .unwrap();
    let mut history = openapp_text::DocHistory::new();
    history.snapshot(&doc, DocCaret::start(), SnapshotSource::Structural);
    assert!(doc.remove_region(id));
    history.undo(&mut doc, DocCaret::start()).unwrap();
    assert_eq!(region_value(&doc, id), "header");
    assert_eq!(
        doc.page_region(PageRegionRole::Header),
        Some(region_binding(id))
    );
    history.redo(&mut doc, DocCaret::start()).unwrap();
    assert!(doc.region(id).is_none());
    assert_eq!(doc.page_region(PageRegionRole::Header), None);
}
#[test]
fn shared_handle_transaction_creates_and_binds_region_in_one_native_history_step() {
    let shared = SharedRichDocModel::new(region_doc());
    let handle = openapp_widgets::rich_doc_area_shared(shared.clone()).handle();
    let original = handle.edit_state();
    let result = handle
        .transaction(shared.revision(), |draft, _state| {
            let id = draft.create_region(region_text("header")).unwrap();
            draft
                .set_page_region(PageRegionRole::Header, Some(region_binding(id)))
                .unwrap();
            Ok::<_, ()>(id)
        })
        .unwrap();
    let id = result.value;
    assert_eq!(region_value(&shared.borrow_untracked(), id), "header");
    assert!(handle.undo());
    assert!(shared.borrow_untracked().region(id).is_none());
    assert_eq!(
        shared
            .borrow_untracked()
            .page_region(PageRegionRole::Header),
        None
    );
    assert_eq!(handle.edit_state(), original);
    assert!(!handle.undo());
    assert!(handle.redo());
    assert_eq!(region_value(&shared.borrow_untracked(), id), "header");
    assert_eq!(
        shared
            .borrow_untracked()
            .page_region(PageRegionRole::Header),
        Some(region_binding(id))
    );
}
#[test]
fn rejected_region_batch_keeps_existing_content_bindings_revision_and_redo() {
    let mut doc = region_doc();
    let id = doc.create_region(region_text("header")).unwrap();
    doc.set_page_region(PageRegionRole::Header, Some(region_binding(id)))
        .unwrap();
    let shared = SharedRichDocModel::new(doc);
    let handle = openapp_widgets::rich_doc_area_shared(shared.clone()).handle();
    handle
        .with_history(SnapshotSource::Structural, |draft| {
            draft
                .replace_region_content(id, region_text("accepted"))
                .unwrap();
        })
        .unwrap();
    assert!(handle.undo());
    let revision = shared.revision();
    let rejected = handle.transaction(revision, |draft, _state| {
        assert!(draft.remove_region(id));
        let _ = draft.create_region(region_text("discard")).unwrap();
        Err::<(), _>("cancel")
    });
    assert!(matches!(
        rejected,
        Err(openapp_text::DocTransactionError::Rejected("cancel"))
    ));
    assert_eq!(shared.revision(), revision);
    assert_eq!(region_value(&shared.borrow_untracked(), id), "header");
    assert_eq!(
        shared
            .borrow_untracked()
            .page_region(PageRegionRole::Header),
        Some(region_binding(id))
    );
    assert!(handle.redo());
    assert_eq!(region_value(&shared.borrow_untracked(), id), "accepted");
}
