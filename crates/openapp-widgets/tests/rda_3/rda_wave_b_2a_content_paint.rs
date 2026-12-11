//! RDA-2a structural discriminator: real content bodies, never docs or claims.
#![forbid(unsafe_code)]
use syn::visit::Visit;
#[derive(Default)]
struct ContentBodies {
    tables: usize,
    embeds: usize,
    objects: usize,
}
// Preparation also matches table layouts but emits no paint. Count all real
// function/method bodies accepting a paint context, including newly added
// helpers; names and presentation branches do not exempt another paint body.
fn accepts_paint_context(signature: &syn::Signature) -> bool {
    struct Context(bool);
    impl<'ast> Visit<'ast> for Context {
        fn visit_type_path(&mut self, ty: &'ast syn::TypePath) {
            self.0 |= ty.path.segments.last().is_some_and(|part| {
                part.ident == "PaintCtx" || part.ident == "LocalPaintCtx" || part.ident == "Painter"
            });
            syn::visit::visit_type_path(self, ty);
        }
    }
    let mut context = Context(false);
    for argument in &signature.inputs {
        if let syn::FnArg::Typed(argument) = argument {
            context.visit_type(&argument.ty);
        }
    }
    context.0
}
// A live painter may compute an optional native extent in a nested
// callback. Its closed scalar/lookup projection is preparation, even though
// the enclosing method receives PaintCtx. Unknown calls, macros, mutation or
// drawing prevent this classification and remain visible to the counter.
fn metric_projection_only(closure: &syn::ExprClosure) -> bool {
    let syn::Expr::Block(block) = closure.body.as_ref() else {
        return false;
    };
    let Some(syn::Stmt::Expr(syn::Expr::Call(tail), None)) = block.block.stmts.last() else {
        return false;
    };
    if !matches!(tail.func.as_ref(),syn::Expr::Path(path)if path.path.is_ident("Some"))
        || tail.args.len() != 1
        || !matches!(&tail.args[0], syn::Expr::Tuple(_))
    {
        return false;
    }
    struct Pure {
        safe: bool,
        metric: bool,
    }
    impl<'ast> Visit<'ast> for Pure {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            self.safe &=
                matches!(call.func.as_ref(),syn::Expr::Path(path)if path.path.is_ident("Some"));
            syn::visit::visit_expr_call(self, call);
        }
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            let name = call.method.to_string();
            self.safe &= [
                "as_ref",
                "entries",
                "get",
                "last",
                "height",
                "min",
                "max",
                "content_insets",
            ]
            .contains(&name.as_str());
            self.metric |= name == "height";
            syn::visit::visit_expr_method_call(self, call);
        }
        fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
            self.safe &= !path.path.is_ident("ctx");
            syn::visit::visit_expr_path(self, path);
        }
        fn visit_macro(&mut self, _: &'ast syn::Macro) {
            self.safe = false;
        }
        fn visit_expr_assign(&mut self, _: &'ast syn::ExprAssign) {
            self.safe = false;
        }
        fn visit_expr_unsafe(&mut self, _: &'ast syn::ExprUnsafe) {
            self.safe = false;
        }
    }
    let mut pure = Pure {
        safe: true,
        metric: false,
    };
    pure.visit_block(&block.block);
    pure.safe && pure.metric
}
impl<'a> Visit<'a> for ContentBodies {
    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        if accepts_paint_context(&item.sig) {
            self.visit_block(&item.block);
        }
    }
    fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
        if accepts_paint_context(&item.sig) {
            self.visit_block(&item.block);
        }
    }
    fn visit_expr_closure(&mut self, closure: &'a syn::ExprClosure) {
        if !metric_projection_only(closure) {
            syn::visit::visit_expr_closure(self, closure);
        }
    }
    fn visit_pat_tuple_struct(&mut self, item: &'a syn::PatTupleStruct) {
        let parts: Vec<_> = item
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        if parts.ends_with(&["BlockLayoutKind".into(), "Table".into()]) {
            self.tables += 1;
        }
        syn::visit::visit_pat_tuple_struct(self, item);
    }
    fn visit_expr_struct(&mut self, item: &'a syn::ExprStruct) {
        let parts: Vec<_> = item
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        if parts.ends_with(&["DocFragmentContent".into(), "Embed".into()]) {
            self.embeds += 1;
        }
        if parts.ends_with(&["DocFragmentContent".into(), "Object".into()]) {
            self.objects += 1;
        }
        syn::visit::visit_expr_struct(self, item);
    }
}
fn bodies(source: &str) -> ContentBodies {
    let mut found = ContentBodies::default();
    found.visit_file(&syn::parse_file(source).unwrap());
    found
}
fn actual() -> ContentBodies {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = ContentBodies::default();
    for relative in ["src/rich_doc_area/paint.rs", "src/rich_doc_area/content.rs"] {
        let text = std::fs::read_to_string(root.join(relative)).unwrap();
        found.visit_file(&syn::parse_file(&text).unwrap());
    }
    found
}

#[test]
fn one_actual_table_content_body_for_both_presentations() {
    assert_eq!(
        actual().tables,
        1,
        "continuous and paged must dispatch to one real table paint body"
    );
}
#[test]
fn one_actual_embed_content_body_for_both_presentations() {
    assert_eq!(
        actual().embeds,
        1,
        "continuous and paged must construct the embed paint through one content body"
    );
}
#[test]
fn one_actual_inline_object_content_body_for_both_presentations() {
    assert_eq!(
        actual().objects,
        1,
        "continuous and paged must construct inline-object paint through one content body"
    );
}
#[test]
fn content_counter_ignores_comments_literals_and_wrong_enum_owners() {
    let fake = r#"// BlockLayoutKind::Table(rows) => {}
        fn f(x: Other) { let _="DocFragmentContent::Object { renderer, payload }";
            match x { Other::Table(rows) => {} }
            let _ = Other::Embed { registry, payload };
        }"#;
    let found = bodies(fake);
    assert_eq!((found.tables, found.embeds, found.objects), (0, 0, 0));
    let real = bodies("fn f(ctx: &mut PaintCtx, x: BlockLayoutKind) { match x { BlockLayoutKind::Table(rows)=>{} } let _=DocFragmentContent::Embed { registry, payload }; let _=DocFragmentContent::Object { renderer, payload }; }");
    assert_eq!((real.tables, real.embeds, real.objects), (1, 1, 1));
}

#[test]
fn content_counter_distinguishes_preparation_and_duplicate_paint_bodies() {
    let preparation =
        "fn prepare(x: BlockLayoutKind) { match x { BlockLayoutKind::Table(rows) => {} } }";
    assert_eq!(bodies(preparation).tables, 0);
    let paint = "fn paint(ctx: &mut PaintCtx, x: BlockLayoutKind) { match x { BlockLayoutKind::Table(rows) => {} } }";
    assert_eq!(bodies(&format!("{preparation} {paint}")).tables, 1);
    let second = "impl Other { fn paint(&self, ctx: &mut LocalPaintCtx, x: BlockLayoutKind) { match x { BlockLayoutKind::Table(rows) => {} } } }";
    assert_eq!(bodies(&format!("{paint} {second}")).tables, 2);
    let metric = r#"fn paint(ctx:&mut PaintCtx,x:BlockLayoutKind){
        let extent=preview.and_then(|preview| {
            let entry=index.entries().get(preview.block)?;
            let BlockLayoutKind::Table(rows)=&entry.kind else{return None;};
            let row=rows.get(preview.row)?;let last=row.paras.last()?;
            let bottom=entry.y+row.top+last.shaped.height();Some((preview.block,entry.height.max(bottom)))
        });
        match x {BlockLayoutKind::Table(rows)=>ctx.painter.fill_rect(bounds,ink)}
    }"#;
    assert_eq!(
        bodies(metric).tables,
        1,
        "closed native extent calculation emits no second table paint"
    );
    let drawing = metric.replace(
        "let bottom=",
        "ctx.painter.fill_rect(bounds,ink);let bottom=",
    );
    assert_eq!(
        bodies(&drawing).tables,
        2,
        "a callback that really paints cannot be classified as metrics"
    );
    let unknown = metric.replace("last.shaped.height()", "unknown_renderer(ctx)");
    assert_eq!(
        bodies(&unknown).tables,
        2,
        "an unknown callback cannot silently become a pure projection"
    );
    let context_read = metric.replace("last.shaped.height()", "ctx.height()");
    assert_eq!(
        bodies(&context_read).tables,
        2,
        "a native metric name does not hide access to the painter context"
    );
}
