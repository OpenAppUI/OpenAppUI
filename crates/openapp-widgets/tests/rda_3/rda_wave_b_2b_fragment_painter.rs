//! RED-first: one content fragment body, editor bands, and real partial repaint culling.
#![forbid(unsafe_code)]
use super::rda_wave_b_7a_page_stack::{calls, source};
use std::collections::BTreeSet;
use syn::visit::Visit;
#[path = "../support/keyboard_damage_setup.rs"]
mod keyboard_damage_setup;
#[derive(Default)]
struct Sites {
    glyphs: Vec<(String, String)>,
    raw_bands: usize,
    print_link_bands: usize,
    band_constructors: usize,
}
// A native text-range query can describe PDF link metadata without owning
// an editor selection painter. Admit only a dominating Print-only gate and a
// closed geometry-to-annotation program; any ink/helper/assignment rejects.
fn print_link_metadata(function: &syn::ItemFn) -> bool {
    fn path(expression: &syn::Expr, name: &str) -> bool {
        matches!(expression,syn::Expr::Path(path)if path.path.is_ident(name))
    }
    fn field(expression: &syn::Expr, owner: &str, name: &str) -> bool {
        matches!(expression,syn::Expr::Field(field)if matches!(&field.member,syn::Member::Named(member)if member==name)
            && path(&field.base,owner))
    }
    let Some(syn::FnArg::Typed(context)) = function.sig.inputs.first() else {
        return false;
    };
    let syn::Pat::Ident(context_name) = &*context.pat else {
        return false;
    };
    let syn::Type::Reference(context_type) = &*context.ty else {
        return false;
    };
    if !matches!(&*context_type.elem,syn::Type::Path(path)if path.path.segments.last().is_some_and(|part|part.ident=="PaintCtx"))
    {
        return false;
    }
    let context_name = context_name.ident.to_string();
    let Some(syn::Stmt::Expr(syn::Expr::If(gate), _)) = function.block.stmts.first() else {
        return false;
    };
    let syn::Expr::Binary(condition) = &*gate.cond else {
        return false;
    };
    let print = matches!(&*condition.right,syn::Expr::Path(path)if path.path.segments.iter()
        .map(|part|part.ident.to_string()).collect::<Vec<_>>().ends_with(&["PaintTarget".into(),"Print".into()]));
    if !matches!(condition.op, syn::BinOp::Ne(_))
        || !field(&condition.left, &context_name, "target")
        || !print
        || gate.else_branch.is_some()
        || gate.then_branch.stmts.len() != 1
        || !matches!(&gate.then_branch.stmts[0],syn::Stmt::Expr(syn::Expr::Return(ret),_)if ret.expr.is_none())
    {
        return false;
    }
    struct Metadata<'a> {
        context: &'a str,
        valid: bool,
        queries: usize,
        annotations: usize,
    }
    impl<'ast> Visit<'ast> for Metadata<'_> {
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if call.method == "selection_rects" {
                self.queries += 1;
            } else if call.method == "annotate_link"
                && field(&call.receiver, self.context, "painter")
            {
                self.annotations += 1;
            } else if !["as_ref", "clone", "min", "max", "map_or_else"]
                .iter()
                .any(|name| call.method == *name)
            {
                self.valid = false;
            }
            syn::visit::visit_expr_method_call(self, call);
        }
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if !matches!(&*call.func,syn::Expr::Path(path)if path.path.segments.iter().map(|part|part.ident.to_string())
                .collect::<Vec<_>>().ends_with(&["Rect".into(),"new".into()]))
            {
                self.valid = false;
            }
            syn::visit::visit_expr_call(self, call);
        }
        fn visit_expr_assign(&mut self, expression: &'ast syn::ExprAssign) {
            self.valid = false;
            syn::visit::visit_expr_assign(self, expression);
        }
        fn visit_expr_binary(&mut self, expression: &'ast syn::ExprBinary) {
            if matches!(
                expression.op,
                syn::BinOp::AddAssign(_)
                    | syn::BinOp::SubAssign(_)
                    | syn::BinOp::MulAssign(_)
                    | syn::BinOp::DivAssign(_)
                    | syn::BinOp::RemAssign(_)
                    | syn::BinOp::BitXorAssign(_)
                    | syn::BinOp::BitAndAssign(_)
                    | syn::BinOp::BitOrAssign(_)
                    | syn::BinOp::ShlAssign(_)
                    | syn::BinOp::ShrAssign(_)
            ) {
                self.valid = false;
            }
            syn::visit::visit_expr_binary(self, expression);
        }
    }
    let mut metadata = Metadata {
        context: &context_name,
        valid: true,
        queries: 0,
        annotations: 0,
    };
    metadata.visit_block(&function.block);
    metadata.valid && metadata.queries == 1 && metadata.annotations == 1
}
fn sites(text: &str) -> Sites {
    struct Scan<'a> {
        owner: &'a str,
        method: &'a str,
        found: &'a mut Sites,
        metadata: bool,
    }
    impl<'a> Visit<'a> for Scan<'_> {
        fn visit_expr_method_call(&mut self, node: &'a syn::ExprMethodCall) {
            if node.method == "selection_rects" {
                if self.metadata {
                    self.found.print_link_bands += 1;
                } else {
                    self.found.raw_bands += 1;
                }
            }
            if node.method == "draw_paragraph"
                && node.args.first().is_some_and(
                    |arg| matches!(arg,syn::Expr::Path(path)if path.path.is_ident("glyph_shaped")),
                )
            {
                self.found
                    .glyphs
                    .push((self.owner.into(), self.method.into()));
            }
            syn::visit::visit_expr_method_call(self, node);
        }
        fn visit_expr_call(&mut self, node: &'a syn::ExprCall) {
            if let syn::Expr::Path(path) = &*node.func {
                let names: Vec<_> = path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                if names.ends_with(&["EditingLayer".into(), "Band".into()]) {
                    self.found.band_constructors += 1;
                }
            }
            syn::visit::visit_expr_call(self, node);
        }
    }
    let mut found = Sites::default();
    for item in syn::parse_file(text).unwrap().items {
        match item {
            syn::Item::Impl(item) => {
                let syn::Type::Path(ty) = *item.self_ty else {
                    continue;
                };
                let owner = ty.path.segments.last().unwrap().ident.to_string();
                for item in item.items {
                    if let syn::ImplItem::Fn(method) = item {
                        Scan {
                            owner: &owner,
                            method: &method.sig.ident.to_string(),
                            found: &mut found,
                            metadata: false,
                        }
                        .visit_block(&method.block);
                    }
                }
            }
            syn::Item::Fn(item) => Scan {
                owner: "<module>",
                method: &item.sig.ident.to_string(),
                found: &mut found,
                metadata: print_link_metadata(&item),
            }
            .visit_block(&item.block),
            _ => {}
        }
    }
    found
}
fn function_calls(text: &str, owner: &str, method: &str) -> BTreeSet<String> {
    #[derive(Default)]
    struct Scan(BTreeSet<String>);
    impl<'a> Visit<'a> for Scan {
        fn visit_expr_call(&mut self, node: &'a syn::ExprCall) {
            if let syn::Expr::Path(path) = &*node.func {
                self.0
                    .insert(path.path.segments.last().unwrap().ident.to_string());
            }
            syn::visit::visit_expr_call(self, node);
        }
    }
    let mut found = Scan::default();
    for item in syn::parse_file(text).unwrap().items {
        if let syn::Item::Fn(item) = &item {
            if owner == "<module>" && item.sig.ident == method {
                found.visit_block(&item.block);
            }
            continue;
        }
        let syn::Item::Impl(item) = item else {
            continue;
        };
        let syn::Type::Path(ty) = *item.self_ty else {
            continue;
        };
        if ty.path.segments.last().unwrap().ident != owner {
            continue;
        }
        for item in item.items {
            if let syn::ImplItem::Fn(item) = item {
                if item.sig.ident == method {
                    found.visit_block(&item.block);
                }
            }
        }
    }
    found.0
}
#[test]
fn one_actual_fragment_body_receives_both_presentations() {
    let paint = source("src/rich_doc_area/paint.rs");
    let content = source("src/rich_doc_area/content.rs");
    let mut glyphs = sites(&paint).glyphs;
    glyphs.extend(sites(&content).glyphs);
    assert_eq!(
        glyphs,
        [("<module>".into(), "paint_fragment_content".into())],
        "one actual independent content receiver"
    );
    for (text, owner, entry) in [
        (&paint, "RichDocArea", "paint_document"),
        (&content, "<module>", "paint_paged_fragment_content"),
    ] {
        assert!(
            function_calls(text, owner, entry).contains("paint_fragment_content"),
            "{entry} must invoke the actual shared content receiver"
        );
    }
}
#[test]
fn find_and_selection_bands_use_the_editor_paint_home() {
    let mut paint = sites(&source("src/rich_doc_area/paint.rs"));
    let content = sites(&source("src/rich_doc_area/content.rs"));
    paint.raw_bands += content.raw_bands;
    paint.band_constructors += content.band_constructors;
    assert_eq!(
        paint.raw_bands, 0,
        "RichDocArea paint must not own another selection_rects loop"
    );
    assert!(
        paint.band_constructors > 0,
        "actual find bands must consume EditingLayer::Band"
    );
    let editor = syn::parse_file(&source("src/editor/mod.rs")).unwrap();
    assert!(editor.items.iter().any(|item|matches!(item,syn::Item::Enum(item)if item.ident=="EditingLayer"&&item.variants.iter().any(|v|v.ident=="Band"))),"the shared editor enum owns the named band");
}
#[test]
fn paged_content_consumes_the_actual_repaint_door() {
    assert!(
        calls(
            &source("src/rich_doc_area/paint.rs"),
            "RichDocArea",
            "paint_paged"
        )
        .contains("repaint_rect"),
        "paged content must resolve actual damage rather than repaint every viewport fragment"
    );
}
#[test]
fn detector_controls_reject_comments_literals_and_wrong_owners() {
    let fake = sites(
        "// p.selection_rects(range);\nfn f(){let _=\"draw_paragraph(glyph_shaped,origin) EditingLayer::Band\";}",
    );
    assert!(fake.glyphs.is_empty() && fake.raw_bands == 0 && fake.band_constructors == 0);
    let wrong = sites(
        "impl Other{fn paint_fragment_content(){ctx.painter.draw_paragraph(glyph_shaped, origin);}}",
    );
    assert_eq!(
        wrong.glyphs,
        [("Other".into(), "paint_fragment_content".into())]
    );
    let actual = sites(
        "fn paint_fragment_content(){ctx.painter.draw_paragraph(glyph_shaped, origin);crate::editor::EditingLayer::Band(a,b,c,d);}",
    );
    assert_eq!(
        actual.glyphs,
        [("<module>".into(), "paint_fragment_content".into())]
    );
    assert_eq!(actual.band_constructors, 1);
}

use openapp_geo::{space::Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_style::Theme;
use openapp_text::{BytePos, DocCaret, PageSetup, RichDocModel, RichStyle};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
use std::{any::Any, cell::RefCell, rc::Rc};
struct MarkerPainter(Rc<RefCell<Vec<usize>>>);
impl openapp_text::DocObjectRenderer for MarkerPainter {
    fn measure(&self, _: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 16.0,
            height: 16.0,
        }
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        let block = *payload.downcast_ref::<usize>().unwrap();
        self.0.borrow_mut().push(block);
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(13, 40 + block as u8, 233)));
    }
}
fn area<R>(
    h: &HeadlessHarness<WidgetApp>,
    handle: &RichDocAreaHandle,
    read: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = rt.arena();
    let node = arena.get(handle.widget_id().unwrap()).unwrap();
    read((node as &dyn Any).downcast_ref::<RichDocArea>().unwrap())
}
fn exercise_partial_repaint(enforce_cull: bool) {
    let mut model = RichDocModel::new();
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(600.0)
        .with_page_height(900.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(0.0);
    assert!(model.set_page_setup(setup.clone()));
    for block in 0..8 {
        model.push_paragraph(&format!("row {block} marker content"), RichStyle::plain());
        model.insert_object(
            DocCaret {
                block,
                pos: BytePos(0),
            },
            Rc::new(block),
        );
    }
    let model = openapp_text::SharedRichDocModel::new(model);
    let records = Rc::new(RefCell::new(Vec::new()));
    let canvas = rich_doc_area_shared(model.clone())
        .paged(true)
        .font_size(16.0)
        .spellcheck(false)
        .object_renderer(MarkerPainter(records.clone()));
    let handle = canvas.handle();
    let app = WidgetApp::new_once(move || WidgetApp::root(canvas))
        .theme(openapp_signals::Signal::new(Theme::light()));
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 640.0,
        height: 700.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..3 {
        h.tick();
    }
    let target = area(&h, &handle, |a| a.paged_block_fragments_for_test(3)[0]);
    h.click_at(Point::new(
        target.paint_origin.x + 45.0,
        target.clip_top_window + 8.0,
    ));
    handle.set_caret(DocCaret {
        block: 3,
        pos: BytePos(7),
    });
    for _ in 0..3 {
        h.tick();
    }
    // The measured key must not also switch pointer acquisition to keyboard.
    // Existing native setup asserts an ignored F1 changes no document, caret,
    // selection, allocation, scroll or published caret geometry.
    keyboard_damage_setup::isolate(&mut h, || {
        (
            model.revision(),
            model.borrow_untracked().full_text(),
            handle.caret(),
            handle.selection(),
        )
    });
    let initial: BTreeSet<_> = records.borrow().iter().copied().collect();
    assert_eq!(
        initial,
        (0..8).collect(),
        "all eight actual marker callbacks are visible in the full frame"
    );
    if let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        openapp_widgets_testkit::dump::dump_with_traces(
            &mut h,
            &std::path::PathBuf::from(output).join("paged-partial-before"),
            None,
        )
        .unwrap();
    }
    records.borrow_mut().clear();
    let before = h.framebuffer_rgba().to_vec();
    let text_before = model.borrow_untracked().full_text();
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "x".into() }.build());
    h.tick();
    assert_ne!(
        model.borrow_untracked().full_text(),
        text_before,
        "real focused keystroke edits the intended document"
    );
    assert!(
        before.as_slice() != h.framebuffer_rgba(),
        "real native glyph pixels change"
    );
    let damage = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .last_damage_rects_for_test();
    assert!(!damage.is_empty());
    assert!(
        !damage
            .iter()
            .any(|r| r.size.width >= 638.0 && r.size.height >= 698.0),
        "fixture must reach real partial damage, not a whole-widget fallback: {damage:?}"
    );
    let expected: BTreeSet<_> = (0..8)
        .filter(|&block| {
            area(&h, &handle, |a| {
                a.paged_block_fragments_for_test(block).iter().any(|f| {
                    damage.iter().any(|d| {
                        f.paint_origin.x < d.origin.x + d.size.width
                            && f.paint_origin.x + setup.column_width() > d.origin.x
                            && f.clip_top_window < d.origin.y + d.size.height
                            && f.clip_top_window + f.clip_height > d.origin.y
                    })
                })
            })
        })
        .collect();
    assert!(
        !expected.is_empty() && expected.len() < 8,
        "actual damage covers a strict subset of actual fragments"
    );
    let seen: BTreeSet<_> = records.borrow().iter().copied().collect();
    if enforce_cull {
        assert_eq!(
            seen, expected,
            "the production renderer must not invoke unrelated fragment painters"
        );
    }
    if let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        openapp_widgets_testkit::dump::dump_with_traces(
            &mut h,
            &std::path::PathBuf::from(output).join("paged-partial-after"),
            None,
        )
        .unwrap();
    }
}
#[test]
fn paged_keystroke_invokes_only_the_actual_damaged_fragment_painters() {
    openapp_widgets_testkit::on_main(|| exercise_partial_repaint(true));
}
#[test]
fn actual_partial_repaint_reference_capture() {
    if openapp_env::configured("OPENAPP_REFERENCE_OUTPUT") {
        openapp_widgets_testkit::on_main(|| exercise_partial_repaint(false));
    }
}

#[test]
fn link_metadata_does_not_exempt_ink_ungated_work_helpers_or_target_mutation() {
    let metadata = "fn links(ctx:&mut PaintCtx, shape:&Shape) { if ctx.target != openapp_widget::PaintTarget::Print { return; } for rect in shape.selection_rects(range) { ctx.painter.annotate_link(Rect::new(rect.x,rect.y,rect.w,rect.h),url); } }";
    let found = sites(metadata);
    assert_eq!((found.raw_bands, found.print_link_bands), (0, 1));
    for invalid in [
        metadata.replace("ctx.painter.annotate_link", "ctx.painter.fill_rect"),
        metadata.replace("Print", "Window"),
        metadata.replace(
            "if ctx.target != openapp_widget::PaintTarget::Print { return; }",
            "",
        ),
        metadata.replace(
            "for rect",
            "ctx.target = openapp_widget::PaintTarget::Window; for rect",
        ),
        metadata.replace("ctx.painter.annotate_link", "paint_helper"),
        metadata.replace("for rect", "ctx.painter.fill_rect(rect,paint); for rect"),
    ] {
        assert_eq!(
            sites(&invalid).raw_bands,
            1,
            "another selection painter must remain visible: {invalid}"
        );
    }
    assert_eq!(sites(&source("src/rich_doc_area/content.rs")).print_link_bands,1,
        "the actual native print-only link annotation is classified, not skipped by file/function name");
}
