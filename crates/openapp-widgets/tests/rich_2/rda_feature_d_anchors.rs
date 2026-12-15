//! F6a original architecture witnesses; runtime edit/history checks follow the API.
use std::collections::{BTreeMap, BTreeSet};
use syn::visit::Visit;

fn conditional(attrs: &[syn::Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
}

#[derive(Default)]
struct NativeTypes(BTreeMap<String, Vec<syn::Type>>);
impl NativeTypes {
    fn collect(&mut self, items: &[syn::Item]) {
        for item in items {
            let (name, fields) = match item {
                syn::Item::Struct(s) if !conditional(&s.attrs) => (
                    s.ident.to_string(),
                    s.fields
                        .iter()
                        .filter(|f| !conditional(&f.attrs))
                        .map(|f| f.ty.clone())
                        .collect(),
                ),
                syn::Item::Enum(e) if !conditional(&e.attrs) => (
                    e.ident.to_string(),
                    e.variants
                        .iter()
                        .filter(|v| !conditional(&v.attrs))
                        .flat_map(|v| v.fields.iter())
                        .filter(|f| !conditional(&f.attrs))
                        .map(|f| f.ty.clone())
                        .collect(),
                ),
                syn::Item::Type(t) if !conditional(&t.attrs) => {
                    (t.ident.to_string(), vec![(*t.ty).clone()])
                }
                syn::Item::Mod(m) if !conditional(&m.attrs) => {
                    if let Some((_, items)) = &m.content {
                        self.collect(items);
                    }
                    continue;
                }
                _ => continue,
            };
            self.0.insert(name, fields);
        }
    }

    // (contains native address, every carrier owns its state by value).
    fn owned(&self, ty: &syn::Type, seen: &mut BTreeSet<String>) -> (bool, bool) {
        let fold =
            |parts: Vec<(bool, bool)>| (parts.iter().any(|p| p.0), parts.iter().all(|p| p.1));
        match ty {
            syn::Type::Path(p) => {
                let Some(last) = p.path.segments.last() else {
                    return (false, false);
                };
                let name = last.ident.to_string();
                // Rc<()> is a zero-data identity token, cloned through the
                // native snapshot to reject reference ABA. It contains no
                // address or mutable state. Every shared state carrier below
                // remains forbidden, including Rc<RefCell<()>> and Rc<Address>.
                if name == "Rc" {
                    if let syn::PathArguments::AngleBracketed(args) = &last.arguments {
                        if args.args.len() == 1
                            && matches!(&args.args[0],
                            syn::GenericArgument::Type(syn::Type::Tuple(unit)) if unit.elems.is_empty())
                        {
                            return (false, true);
                        }
                    }
                }
                if matches!(
                    name.as_str(),
                    "Rc" | "Arc" | "Weak" | "RefCell" | "Cell" | "Signal" | "SharedRichDocModel"
                ) {
                    return (false, false);
                }
                if name == "DocAddress" {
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
                            .filter_map(|a| match a {
                                syn::GenericArgument::Type(t) => Some(self.owned(t, seen)),
                                _ => None,
                            })
                            .collect(),
                    );
                }
                if !seen.insert(name.clone()) {
                    return (false, true);
                }
                let out = self.0.get(&name).map_or((false, true), |fields| {
                    fold(fields.iter().map(|t| self.owned(t, seen)).collect())
                });
                seen.remove(&name);
                out
            }
            syn::Type::Reference(_) | syn::Type::Ptr(_) => (false, false),
            syn::Type::Tuple(t) => fold(t.elems.iter().map(|t| self.owned(t, seen)).collect()),
            syn::Type::Array(a) => self.owned(&a.elem, seen),
            syn::Type::Paren(p) => self.owned(&p.elem, seen),
            syn::Type::Group(g) => self.owned(&g.elem, seen),
            _ => (false, true),
        }
    }
}

fn owns_anchors(root: &syn::File, child: &syn::File) -> bool {
    let field = root.items.iter().find_map(|item| match item {
        syn::Item::Struct(s) if s.ident == "RichDocModel" && !conditional(&s.attrs) => s
            .fields
            .iter()
            .find(|f| !conditional(&f.attrs) && f.ident.as_ref().is_some_and(|id| id == "anchors")),
        _ => None,
    });
    let Some(field) = field else { return false };
    let mut types = NativeTypes::default();
    types.collect(&root.items);
    types.collect(&child.items);
    types.owned(&field.ty, &mut BTreeSet::new()) == (true, true)
}

fn field(expr: &syn::Expr, owner: &str) -> bool {
    let syn::Expr::Field(f) = expr else {
        return false;
    };
    let syn::Member::Named(name) = &f.member else {
        return false;
    };
    let syn::Expr::Path(base) = f.base.as_ref() else {
        return false;
    };
    name == "anchors" && base.path.is_ident(owner)
}
fn reads_snapshot(expr: &syn::Expr) -> bool {
    struct Read(bool);
    impl<'ast> Visit<'ast> for Read {
        fn visit_expr(&mut self, expr: &'ast syn::Expr) {
            self.0 |= field(expr, "snapshot");
            syn::visit::visit_expr(self, expr);
        }
    }
    let mut read = Read(false);
    read.visit_expr(expr);
    read.0
}
fn restores_anchors(root: &syn::File) -> bool {
    struct Restore(bool);
    impl<'ast> Visit<'ast> for Restore {
        fn visit_item_fn(&mut self, _: &'ast syn::ItemFn) {} // Nested helpers do not execute.
        fn visit_expr_assign(&mut self, expr: &'ast syn::ExprAssign) {
            self.0 |= field(&expr.left, "self") && reads_snapshot(&expr.right);
            syn::visit::visit_expr_assign(self, expr);
        }
        fn visit_expr_method_call(&mut self, expr: &'ast syn::ExprMethodCall) {
            self.0 |= field(&expr.receiver, "self")
                && matches!(
                    expr.method.to_string().as_str(),
                    "restore_from" | "clone_from" | "restore"
                )
                && expr.args.iter().any(reads_snapshot);
            syn::visit::visit_expr_method_call(self, expr);
        }
        fn visit_expr_if(&mut self, expr: &'ast syn::ExprIf) {
            if matches!(expr.cond.as_ref(), syn::Expr::Lit(lit) if matches!(lit.lit, syn::Lit::Bool(ref value) if !value.value))
            {
                if let Some((_, other)) = &expr.else_branch {
                    self.visit_expr(other);
                }
            } else {
                syn::visit::visit_expr_if(self, expr);
            }
        }
    }
    root.items.iter().any(|item| {
        let syn::Item::Impl(i) = item else {
            return false;
        };
        let syn::Type::Path(owner) = i.self_ty.as_ref() else {
            return false;
        };
        if conditional(&i.attrs)
            || owner
                .path
                .segments
                .last()
                .is_none_or(|s| s.ident != "RichDocModel")
        {
            return false;
        }
        i.items.iter().any(|item| {
            let syn::ImplItem::Fn(f) = item else {
                return false;
            };
            if f.sig.ident != "restore" || conditional(&f.attrs) {
                return false;
            }
            let mut restore = Restore(false);
            restore.visit_block(&f.block);
            restore.0
        })
    })
}
fn actual() -> (syn::File, syn::File) {
    let root = syn::parse_file(include_str!("../../../openapp-text/src/rich_doc.rs"))
        .expect("native model source parses");
    let declared = root.items.iter().any(
        |item| matches!(item, syn::Item::Mod(m) if m.ident == "anchors" && !conditional(&m.attrs)),
    );
    let child = if declared {
        std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../openapp-text/src/rich_doc/anchors.rs"
        ))
        .expect("declared anchor module exists")
    } else {
        String::new()
    };
    (
        root,
        syn::parse_file(&child).expect("native anchor source parses"),
    )
}

#[test]
fn model_owns_edit_stable_anchor_state() {
    let (root, child) = actual();
    assert!(owns_anchors(&root, &child), "F6a: RichDocModel must own edit-stable native anchor addresses by value; no native anchor owner exists at the checked predecessor");
}
#[test]
fn snapshot_restores_native_anchor_state() {
    let (root, _) = actual();
    assert!(restores_anchors(&root), "F6a: native model restore must restore the same anchor state from its snapshot; independent or missing anchor state cannot survive Undo");
}
#[test]
fn anchor_source_checks_reject_disconnected_or_shared_state() {
    let parse = |s: &str| syn::parse_file(s).unwrap();
    let child = parse("struct AnchorStore { entries: BTreeMap<AnchorId, Record> } struct Record { state: AnchorState } enum AnchorState { Attached(DocAddress), Detached }");
    assert!(owns_anchors(
        &parse("struct RichDocModel { anchors: AnchorStore }"),
        &child
    ));
    assert!(owns_anchors(
        &parse("type Owned = Box<AnchorStore>; struct RichDocModel { anchors: Owned }"),
        &child
    ));
    for source in [
        "// struct RichDocModel { anchors: AnchorStore }",
        r##"const S: &str = r#"struct RichDocModel { anchors: AnchorStore }"#;"##,
        "struct Other { anchors: AnchorStore } struct RichDocModel { blocks: Vec<DocBlock> }",
        r#"struct RichDocModel { #[cfg(feature = "later")] anchors: AnchorStore }"#,
        "struct RichDocModel { anchors: Rc<RefCell<AnchorStore>> }",
        "struct RichDocModel { anchors: &'static AnchorStore }",
    ] {
        assert!(
            !owns_anchors(&parse(source), &child),
            "placebo owner accepted: {source}"
        );
    }
    for body in [
        "self.anchors.restore_from(&snapshot.anchors);",
        "self.anchors = snapshot.anchors.clone();",
    ] {
        assert!(restores_anchors(&parse(&format!(
            "impl RichDocModel {{ fn restore(&mut self, snapshot: &Self) {{ {body} }} }}"
        ))));
    }
    for source in [
        "impl Other { fn restore(&mut self, snapshot: &Self) { self.anchors = snapshot.anchors.clone(); } }",
        "impl RichDocModel { fn restore(&mut self, snapshot: &Self) { let _ = &snapshot.anchors; } }",
        "impl RichDocModel { fn restore(&mut self, snapshot: &Self) { self.other.restore_from(&snapshot.anchors); } }",
        "impl RichDocModel { fn restore(&mut self, snapshot: &Self) { self.anchors.clear(&snapshot.anchors); } }",
        "impl RichDocModel { fn restore(&mut self, snapshot: &Self) { fn helper() { self.anchors = snapshot.anchors.clone(); } } }",
        "impl RichDocModel { fn restore(&mut self, snapshot: &Self) { if false { self.anchors = snapshot.anchors.clone(); } } }",
        r#"impl RichDocModel { #[cfg(feature = "later")] fn restore(&mut self, snapshot: &Self) { self.anchors = snapshot.anchors.clone(); } }"#,
    ] { assert!(!restores_anchors(&parse(source)), "placebo restore accepted: {source}"); }
}

// New-API acceptance witnesses: these join the one joint F6a AP18.
use openapp_model::CellAddr;

use openapp_text::{
    Affinity, AnchorError, AnchorGravity, AnchorId, AnchorState, BytePos, CellCaret, DocAddress,
    DocCaret, DocHistory, DocParagraphEdit, DocSelection, DocTextEdit, DocTransactionError,
    ResolvedDocAddress, RichDocModel, RichStyle, RunFormat, SharedRichDocModel, SnapshotSource,
    StyledParagraphCell, TextAlign,
};
fn at(block: usize, byte: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(byte),
    }
}
fn body(doc: &RichDocModel, block: usize, byte: usize) -> DocAddress {
    doc.address_of(ResolvedDocAddress::Document {
        caret: at(block, byte),
        affinity: Affinity::Upstream,
    })
    .unwrap()
}
fn cell(doc: &RichDocModel, row: u32, col: u32, byte: usize) -> DocAddress {
    doc.address_of(ResolvedDocAddress::Cell {
        caret: CellCaret::new(1, row, col, BytePos(byte)),
        affinity: Affinity::Upstream,
    })
    .unwrap()
}
fn selected(address: DocAddress) -> DocSelection {
    DocSelection::new(address)
}
fn point(doc: &RichDocModel, id: AnchorId) -> DocAddress {
    match doc.anchor(id) {
        Some(AnchorState::Attached(address)) => address,
        state => panic!("expected attached anchor, got {state:?}"),
    }
}
fn byte(doc: &RichDocModel, id: AnchorId) -> usize {
    match point(doc, id) {
        DocAddress::Document { pos, .. }
        | DocAddress::Cell { pos, .. }
        | DocAddress::Region { pos, .. } => pos.0,
    }
}
fn seeded(text: &str) -> RichDocModel {
    let mut doc = RichDocModel::new();
    doc.insert_text(at(0, 0), text);
    doc
}
fn table(text: &str) -> RichDocModel {
    let mut doc = seeded("body");
    doc.push_table(2, 2);
    for row in 0..2 {
        for col in 0..2 {
            assert!(doc.set_table_cell(
                1,
                CellAddr::new(row, col),
                StyledParagraphCell::with_text(text, RichStyle::plain())
            ));
        }
    }
    doc
}
#[test]
fn native_utf8_splices_preserve_gravity_and_visual_affinity() {
    let mut doc = seeded("aé🙂z");
    let address = body(&doc, 0, 3);
    let before = doc.create_anchor(address, AnchorGravity::Before).unwrap();
    let after = doc.create_anchor(address, AnchorGravity::After).unwrap();
    let tail = doc
        .create_anchor(body(&doc, 0, 7), AnchorGravity::After)
        .unwrap();
    doc.insert_text(at(0, 3), "漢");
    assert_eq!(
        (byte(&doc, before), byte(&doc, after), byte(&doc, tail)),
        (3, 6, 10)
    );
    assert_eq!(point(&doc, after), body(&doc, 0, 6));
    doc.delete_range(at(0, 1), at(0, 10));
    assert_eq!(doc.full_text(), "az");
    assert_eq!(
        (byte(&doc, before), byte(&doc, after), byte(&doc, tail)),
        (1, 1, 1)
    );
    assert_eq!(doc.anchor_gravity(before), Some(AnchorGravity::Before));
}
#[test]
fn repeated_text_uses_actual_insertion_location() {
    let mut doc = seeded("aaaa");
    let id = doc
        .create_anchor(body(&doc, 0, 2), AnchorGravity::After)
        .unwrap();
    doc.insert_text(at(0, 2), "a");
    assert_eq!(byte(&doc, id), 3);
    doc.insert_text(at(0, 4), "a");
    assert_eq!(byte(&doc, id), 3);
    doc.insert_text(at(0, 0), "a");
    assert_eq!(byte(&doc, id), 4);
}
#[test]
fn selection_replacement_collapses_then_applies_insertion_gravity() {
    let mut doc = seeded("abcdef");
    let address = body(&doc, 0, 3);
    let before = doc.create_anchor(address, AnchorGravity::Before).unwrap();
    let after = doc.create_anchor(address, AnchorGravity::After).unwrap();
    let selection = DocSelection::new(body(&doc, 0, 5)).with_anchor(Some(body(&doc, 0, 1)));
    doc.edit_text(selection, DocTextEdit::Insert("Ω")).unwrap();
    assert_eq!(doc.full_text(), "aΩf");
    assert_eq!((byte(&doc, before), byte(&doc, after)), (1, 3));
}
#[test]
fn body_split_merge_preserves_identity_and_boundary_gravity() {
    let mut doc = seeded("abcd");
    let left = doc.block(0).id();
    let before = doc
        .create_anchor(body(&doc, 0, 2), AnchorGravity::Before)
        .unwrap();
    let after = doc
        .create_anchor(body(&doc, 0, 2), AnchorGravity::After)
        .unwrap();
    let tail = doc
        .create_anchor(body(&doc, 0, 3), AnchorGravity::After)
        .unwrap();
    doc.split_paragraph(at(0, 2));
    assert_eq!(point(&doc, before), body(&doc, 0, 2));
    assert_eq!(point(&doc, after), body(&doc, 1, 0));
    assert_eq!(point(&doc, tail), body(&doc, 1, 1));
    doc.merge_with_previous(1);
    assert_eq!(doc.block(0).id(), left);
    assert_eq!(
        (byte(&doc, before), byte(&doc, after), byte(&doc, tail)),
        (2, 2, 3)
    );
}
#[test]
fn multi_paragraph_deletion_collapses_removed_text_and_maps_surviving_tail() {
    let mut doc = seeded("");
    doc.insert_multiline(at(0, 0), "ab\nCD\nxyz");
    let middle = doc
        .create_anchor(body(&doc, 1, 1), AnchorGravity::After)
        .unwrap();
    let tail = doc
        .create_anchor(body(&doc, 2, 2), AnchorGravity::After)
        .unwrap();
    doc.delete_range(at(0, 1), at(2, 1));
    assert_eq!(doc.full_text(), "ayz");
    assert_eq!(point(&doc, middle), body(&doc, 0, 1));
    assert_eq!(point(&doc, tail), body(&doc, 0, 2));
    doc.insert_text(at(0, 1), "Q");
    assert_eq!(byte(&doc, middle), 2);
}
#[test]
fn cell_text_edits_are_exact_and_formatting_does_not_rebase() {
    let mut doc = table("aaaa");
    let address = cell(&doc, 0, 0, 2);
    let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
    doc.edit_text(selected(address), DocTextEdit::Insert("a"))
        .unwrap();
    assert_eq!(byte(&doc, id), 3);
    assert!(doc.set_cell_run_format(1, CellAddr::new(0, 0), 0, 5, RunFormat::Bold, true));
    assert_eq!(byte(&doc, id), 3);
    assert!(doc.edit_paragraphs(
        selected(point(&doc, id)),
        DocParagraphEdit::Alignment(TextAlign::Center)
    ));
    assert_eq!(byte(&doc, id), 3);
    assert!(doc.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("zz", RichStyle::plain())
    ));
    assert_eq!(point(&doc, id), cell(&doc, 0, 0, 2));
}
#[test]
fn cell_split_and_merge_map_the_flat_newline_once() {
    let mut doc = table("abcd");
    let address = cell(&doc, 0, 0, 2);
    let before = doc.create_anchor(address, AnchorGravity::Before).unwrap();
    let after = doc.create_anchor(address, AnchorGravity::After).unwrap();
    let tail = doc
        .create_anchor(cell(&doc, 0, 0, 3), AnchorGravity::After)
        .unwrap();
    let split = doc
        .edit_text(selected(address), DocTextEdit::Split)
        .unwrap();
    assert_eq!(
        (byte(&doc, before), byte(&doc, after), byte(&doc, tail)),
        (2, 3, 4)
    );
    doc.edit_text(split, DocTextEdit::DeleteBackward).unwrap();
    assert_eq!(
        (byte(&doc, before), byte(&doc, after), byte(&doc, tail)),
        (2, 2, 3)
    );
}
#[test]
fn axis_insertions_and_unrelated_removals_keep_the_same_cell() {
    let mut doc = table("abc");
    let address = cell(&doc, 1, 1, 1);
    let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
    assert!(doc.insert_row(1, 0));
    assert!(doc.insert_col(1, 0));
    assert_eq!(point(&doc, id), address);
    assert!(
        matches!(doc.resolve_address(point(&doc,id)),Some(ResolvedDocAddress::Cell { caret, .. }) if (caret.row,caret.col)==(2,2))
    );
    assert!(doc.delete_row(1, 0));
    assert!(doc.delete_col(1, 0));
    assert_eq!(point(&doc, id), address);
    assert!(
        matches!(doc.resolve_address(point(&doc,id)),Some(ResolvedDocAddress::Cell { caret, .. }) if (caret.row,caret.col)==(1,1))
    );
}
#[test]
fn deleting_owning_row_column_or_table_detaches_and_native_undo_restores() {
    for operation in 0..3 {
        let mut doc = table("abc");
        let address = cell(&doc, 1, 1, 1);
        let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
        let mut history = DocHistory::new();
        history.snapshot(&doc, at(0, 0), SnapshotSource::Structural);
        match operation {
            0 => assert!(doc.delete_row(1, 1)),
            1 => assert!(doc.delete_col(1, 1)),
            _ => {
                doc.remove_atomic(1);
            }
        }
        assert_eq!(doc.anchor(id), Some(AnchorState::Detached));
        history.undo(&mut doc, at(0, 0)).unwrap();
        assert_eq!(point(&doc, id), address);
        history.redo(&mut doc, at(0, 0)).unwrap();
        assert_eq!(doc.anchor(id), Some(AnchorState::Detached));
    }
}
#[test]
fn invalid_creation_and_repeated_removal_do_not_mutate_or_allocate() {
    let mut doc = seeded("éx");
    let address = body(&doc, 0, 0);
    let revision = doc.version();
    let DocAddress::Document {
        block, affinity, ..
    } = address
    else {
        unreachable!()
    };
    for pos in [1, 4, usize::MAX] {
        assert_eq!(
            doc.create_anchor(
                DocAddress::Document {
                    block,
                    pos: BytePos(pos),
                    affinity
                },
                AnchorGravity::After
            ),
            Err(AnchorError::InvalidAddress)
        );
        assert_eq!(doc.version(), revision);
    }
    let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
    assert_eq!(id.get(), 0);
    assert!(doc.remove_anchor(id));
    let revision = doc.version();
    assert!(!doc.remove_anchor(id));
    assert_eq!(doc.version(), revision);
    assert_eq!(doc.anchor(id), None);
    let rule = doc.push_rule();
    let revision = doc.version();
    assert_eq!(
        doc.create_anchor(
            DocAddress::Document {
                block: rule,
                pos: BytePos(0),
                affinity
            },
            AnchorGravity::After
        ),
        Err(AnchorError::InvalidAddress)
    );
    assert_eq!(doc.version(), revision);
    assert!(
        doc.create_anchor(address, AnchorGravity::After)
            .unwrap()
            .get()
            > id.get()
    );
}
#[test]
fn snapshot_restore_keeps_exact_anchor_state_and_allocation_highwater() {
    let mut doc = seeded("abcd");
    let address = body(&doc, 0, 2);
    let original = doc.create_anchor(address, AnchorGravity::After).unwrap();
    let snapshot = doc.clone();
    let future = doc.create_anchor(address, AnchorGravity::Before).unwrap();
    assert!(doc.remove_anchor(original));
    doc.insert_text(at(0, 0), "Q");
    doc.restore(&snapshot);
    assert_eq!(point(&doc, original), address);
    assert_eq!(doc.anchor(future), None);
    let next = doc.create_anchor(address, AnchorGravity::After).unwrap();
    assert!(next.get() > future.get());
}
#[test]
fn object_and_clipboard_paths_map_object_bytes_in_body_and_cell() {
    let mut source = seeded("");
    source.insert_object(at(0, 0), std::rc::Rc::new("object"));
    let clip = source.slice_in_range(at(0, 0), at(0, 3));
    let mut doc = table("");
    let body_id = doc
        .create_anchor(body(&doc, 0, 0), AnchorGravity::After)
        .unwrap();
    let cell_id = doc
        .create_anchor(cell(&doc, 0, 0, 0), AnchorGravity::After)
        .unwrap();
    doc.insert_slice(at(0, 0), &clip);
    assert_eq!(byte(&doc, body_id), 3);
    doc.insert_object(at(0, 0), std::rc::Rc::new("second"));
    assert_eq!(byte(&doc, body_id), 6);
    doc.paste_selection(selected(cell(&doc, 0, 0, 0)), &clip)
        .unwrap();
    assert_eq!(byte(&doc, cell_id), 3);
}
#[test]
fn block_reorder_preserves_anchor_identity_without_byte_rebasing() {
    let mut doc = seeded("");
    doc.insert_multiline(at(0, 0), "first\nsecond");
    let address = body(&doc, 1, 3);
    let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
    assert!(doc.move_block(1, 0));
    assert_eq!(point(&doc, id), address);
    assert!(
        matches!(doc.resolve_address(address),Some(ResolvedDocAddress::Document { caret,.. }) if caret.block==0 && caret.pos==BytePos(3))
    );
}
#[test]
fn handle_transaction_carries_anchors_through_one_native_undo_and_rejection() {
    let mut doc = seeded("alpha");
    let address = body(&doc, 0, 2);
    let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
    let shared = SharedRichDocModel::new(doc);
    let handle = openapp_widgets::rich_doc_area_shared(shared.clone()).handle();
    let result = handle
        .transaction(shared.revision(), |draft, _state| {
            draft.insert_text(at(0, 0), "Q");
            let new = draft
                .create_anchor(body(draft, 0, 1), AnchorGravity::Before)
                .unwrap();
            Ok::<_, ()>(new)
        })
        .unwrap();
    let created = result.value;
    assert_eq!(byte(&shared.borrow_untracked(), id), 3);
    assert!(shared.borrow_untracked().anchor(created).is_some());
    assert!(handle.undo());
    assert_eq!(point(&shared.borrow_untracked(), id), address);
    assert_eq!(shared.borrow_untracked().anchor(created), None);
    assert!(!handle.undo());
    assert!(handle.redo());
    assert_eq!(byte(&shared.borrow_untracked(), id), 3);
    assert!(shared.borrow_untracked().anchor(created).is_some());
    let revision = shared.revision();
    let rejected = handle.transaction(revision, |draft, _| {
        assert!(draft.remove_anchor(id));
        draft.insert_text(at(0, 0), "discard");
        Err::<(), _>("cancel")
    });
    assert!(matches!(
        rejected,
        Err(DocTransactionError::Rejected("cancel"))
    ));
    assert_eq!(shared.revision(), revision);
    assert_eq!(byte(&shared.borrow_untracked(), id), 3);
    let called = std::cell::Cell::new(false);
    let stale = shared.transaction(revision - 1, |_| {
        called.set(true);
        Ok::<_, ()>(())
    });
    assert!(matches!(
        stale,
        Err(DocTransactionError::StaleRevision { .. })
    ));
    assert!(!called.get());
}

#[test]
fn deleting_all_body_text_collapses_body_points_but_detaches_deleted_cells() {
    let mut doc = table("cell");
    doc.push_paragraph("tail", RichStyle::plain());
    let body_id = doc
        .create_anchor(body(&doc, 2, 1), AnchorGravity::After)
        .unwrap();
    let cell_id = doc
        .create_anchor(cell(&doc, 0, 0, 1), AnchorGravity::After)
        .unwrap();
    let count = doc.block_count();
    doc.delete_range(at(0, 0), at(count, 0));
    assert_eq!(doc.full_text(), "");
    assert_eq!(point(&doc, body_id), body(&doc, 0, 0));
    assert_eq!(doc.anchor(cell_id), Some(AnchorState::Detached));
}
#[test]
fn automatic_list_marker_removal_collapses_body_and_cell_points() {
    let mut doc = seeded("- ");
    let address = body(&doc, 0, 2);
    let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
    doc.convert_auto_list(selected(address)).unwrap();
    assert_eq!(byte(&doc, id), 0);
    let mut doc = table("- ");
    let address = cell(&doc, 0, 0, 2);
    let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
    doc.convert_auto_list(selected(address)).unwrap();
    assert_eq!(byte(&doc, id), 0);
}

#[test]
fn addressed_cell_object_insertion_rebases_once_and_payload_touch_keeps_positions() {
    let mut doc = table("abc");
    let address = cell(&doc, 0, 0, 1);
    let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
    let start = cell(&doc, 0, 0, 0);
    let (_, object) = doc
        .insert_object_selection(selected(start), std::rc::Rc::new("object"))
        .unwrap();
    assert_eq!(byte(&doc, id), 4);
    assert!(doc.touch_object_at_address(start, object));
    assert_eq!(
        byte(&doc, id),
        4,
        "payload invalidation preserves text positions instead of replacing the whole cell"
    );
    assert_eq!(point(&doc, id), cell(&doc, 0, 0, 4));
}

#[test]
fn replacing_the_pristine_body_seed_detaches_its_retired_owner() {
    let mut doc = RichDocModel::new();
    let address = body(&doc, 0, 0);
    let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
    doc.push_paragraph("replacement", RichStyle::plain());
    assert_eq!(doc.anchor(id), Some(AnchorState::Detached));
    assert_eq!(doc.full_text(), "replacement");
}
#[test]
fn combining_grapheme_backspace_and_forward_delete_map_body_and_cell_bytes() {
    for in_cell in [false, true] {
        let mut doc = if in_cell {
            table("Ae\u{301}🙂Z")
        } else {
            seeded("Ae\u{301}🙂Z")
        };
        let address = if in_cell {
            cell(&doc, 0, 0, 4)
        } else {
            body(&doc, 0, 4)
        };
        let id = doc.create_anchor(address, AnchorGravity::After).unwrap();
        let tail_address = if in_cell {
            cell(&doc, 0, 0, 8)
        } else {
            body(&doc, 0, 8)
        };
        let tail = doc
            .create_anchor(tail_address, AnchorGravity::After)
            .unwrap();
        let after = doc
            .edit_text(selected(address), DocTextEdit::DeleteBackward)
            .unwrap();
        assert_eq!((byte(&doc, id), byte(&doc, tail)), (1, 5));
        doc.edit_text(after, DocTextEdit::DeleteForward).unwrap();
        assert_eq!((byte(&doc, id), byte(&doc, tail)), (1, 1));
    }
}

#[test]
fn deleting_the_entire_body_story_maps_to_the_new_empty_survivor() {
    let mut doc = RichDocModel::new();
    doc.push_rule();
    let old = body(&doc, doc.block_count() - 1, 0);
    let id = doc.create_anchor(old, AnchorGravity::After).unwrap();
    let count = doc.block_count();
    doc.delete_range(at(0, 0), at(count, 0));
    assert_eq!(doc.block_count(), 1);
    assert_eq!(doc.full_text(), "");
    assert_eq!(point(&doc, id), body(&doc, 0, 0));
    assert_ne!(point(&doc, id), old);
}

#[test]
fn anchor_identity_token_cannot_carry_shared_location_or_mutable_state() {
    let parse = |source: &str| syn::parse_file(source).unwrap();
    let root = parse("struct RichDocModel { anchors: AnchorStore }");
    let source = "struct AnchorStore { entries: BTreeMap<AnchorId, Record> } struct Record { identity: Rc<()>, state: AnchorState } enum AnchorState { Attached(DocAddress), Detached }";
    assert!(owns_anchors(&root, &parse(source)));
    for shared in [
        "Rc<DocAddress>",
        "Rc<AnchorState>",
        "Rc<RefCell<()>>",
        "Arc<Cell<()>>",
        "Weak<AnchorStore>",
    ] {
        assert!(
            !owns_anchors(&root, &parse(&source.replace("Rc<()>", shared))),
            "identity must not hide shared/mutable address state: {shared}"
        );
    }
    assert!(
        !owns_anchors(&root, &parse("struct AnchorStore { identity: Rc<()> }")),
        "a zero-data identity alone cannot satisfy actual native address ownership"
    );
}
