use syn::visit::{self, Visit};

fn widget_impl<'a>(ast: &'a syn::File, name: &str) -> Option<&'a syn::ItemImpl> {
    ast.items.iter().find_map(|item| match item {
        syn::Item::Impl(item) if item.trait_.as_ref().is_some_and(|(_, path, _)|
            path.segments.last().is_some_and(|part| part.ident == "Widget")) &&
            matches!(&*item.self_ty, syn::Type::Path(ty) if ty.path.segments.last().is_some_and(|part| part.ident == name)) => Some(item),
        _ => None,
    })
}
fn method<'a>(implementation: &'a syn::ItemImpl, name: &str) -> Option<&'a syn::ImplItemFn> {
    implementation.items.iter().find_map(|item| match item {
        syn::ImplItem::Fn(method) if method.sig.ident == name => Some(method),
        _ => None,
    })
}
fn derived_fields(ast: &syn::File, widget: &str) -> std::collections::BTreeSet<String> {
    struct Derived(std::collections::BTreeSet<String>);
    impl<'a> Visit<'a> for Derived {
        fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
            if let syn::Expr::Path(path) = &*call.func {
                let parts: Vec<_> = path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                if parts.ends_with(&["GeometryMount".into(), "derived".into()])
                    && let Some(syn::Expr::Reference(arg)) = call.args.first()
                    && let Some(field) = self_field(&arg.expr)
                {
                    self.0.insert(field);
                }
            }
            visit::visit_expr_call(self, call);
        }
    }
    let Some(geometry) = widget_impl(ast, widget).and_then(|i| method(i, "geometry")) else {
        return Default::default();
    };
    let mut scan = Derived(Default::default());
    scan.visit_block(&geometry.block);
    scan.0
}
pub(super) fn has_derived_binding(ast: &syn::File, widget: &str) -> bool {
    !derived_fields(ast, widget).is_empty()
}
fn self_field(expr: &syn::Expr) -> Option<String> {
    let syn::Expr::Field(field) = expr else {
        return None;
    };
    if !matches!(&*field.base, syn::Expr::Path(path) if path.path.is_ident("self")) {
        return None;
    }
    match &field.member {
        syn::Member::Named(name) => Some(name.to_string()),
        _ => None,
    }
}
fn reactive_field(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::MethodCall(call) if call.method == "is_reactive" && call.args.is_empty() => {
            self_field(&call.receiver)
        }
        _ => None,
    }
}
#[derive(Clone, Default)]
struct Authority {
    frame: bool,
    unbound: std::collections::BTreeSet<String>,
}
fn authority(expr: &syn::Expr, ctx: &str) -> Authority {
    let frame = |expr: &syn::Expr| {
        matches!(expr, syn::Expr::MethodCall(call) if call.method == "detached_frame"
        && call.args.is_empty() && matches!(&*call.receiver, syn::Expr::Path(path) if path.path.is_ident(ctx)))
    };
    match expr {
        syn::Expr::Paren(expr) => authority(&expr.expr, ctx),
        syn::Expr::Binary(expr) if matches!(expr.op, syn::BinOp::And(_)) => {
            let mut a = authority(&expr.left, ctx);
            let b = authority(&expr.right, ctx);
            a.frame |= b.frame;
            a.unbound.extend(b.unbound);
            a
        }
        syn::Expr::Unary(expr) if matches!(expr.op, syn::UnOp::Not(_)) => Authority {
            frame: false,
            unbound: reactive_field(&expr.expr).into_iter().collect(),
        },
        syn::Expr::MethodCall(call) if call.method == "is_some" && frame(&call.receiver) => {
            Authority {
                frame: true,
                ..Default::default()
            }
        }
        syn::Expr::Let(expr) if matches!(&*expr.pat, syn::Pat::TupleStruct(p) if p.path.is_ident("Some")) =>
        {
            if frame(&expr.expr) {
                return Authority {
                    frame: true,
                    ..Default::default()
                };
            }
            if let syn::Expr::MethodCall(call) = &*expr.expr
                && call.method == "filter"
                && frame(&call.receiver)
                && let Some(syn::Expr::Closure(filter)) = call.args.first()
            {
                let mut a = authority(&filter.body, ctx);
                a.frame = true;
                return a;
            }
            Authority::default()
        }
        _ => Authority::default(),
    }
}
pub(super) fn explicit_unbound_preparation(source: &str, widget: &str) -> Result<(), String> {
    let ast = syn::parse_file(source).map_err(|e| e.to_string())?;
    let prepare = widget_impl(&ast, widget)
        .and_then(|i| method(i, "prepare_geometry"))
        .ok_or("missing ordinary prepare_geometry")?;
    let ctx = prepare.sig.inputs.iter().find_map(|arg| match arg {
        syn::FnArg::Typed(arg) if matches!(&*arg.ty, syn::Type::Reference(r) if matches!(&*r.elem,
            syn::Type::Path(p) if p.path.segments.last().is_some_and(|s|s.ident == "GeometryCtx"))) => match &*arg.pat {
                syn::Pat::Ident(name) => Some(name.ident.to_string()), _ => None,
            }, _ => None,
    }).ok_or("missing real GeometryCtx argument")?;
    struct Scan {
        ctx: String,
        facts: Authority,
        writes: usize,
        fields: std::collections::BTreeSet<String>,
        invalid: bool,
    }
    impl<'a> Visit<'a> for Scan {
        fn visit_block(&mut self, block: &'a syn::Block) {
            let saved = self.facts.clone();
            for stmt in &block.stmts {
                self.visit_stmt(stmt);
                // The bound arm exits this block before any fallback writer.
                if let syn::Stmt::Expr(syn::Expr::If(branch), _) = stmt
                    && branch.else_branch.is_none()
                    && branch.then_branch.stmts.len() == 1
                    && matches!(
                        branch.then_branch.stmts.first(),
                        Some(syn::Stmt::Expr(syn::Expr::Return(_), _))
                    )
                    && let Some(field) = reactive_field(&branch.cond)
                {
                    self.facts.unbound.insert(field);
                }
            }
            self.facts = saved;
        }
        fn visit_expr_if(&mut self, branch: &'a syn::ExprIf) {
            self.visit_expr(&branch.cond);
            let saved = self.facts.clone();
            let local = authority(&branch.cond, &self.ctx);
            self.facts.frame |= local.frame;
            self.facts.unbound.extend(local.unbound);
            self.visit_block(&branch.then_branch);
            self.facts = saved.clone();
            if let Some((_, other)) = &branch.else_branch {
                self.visit_expr(other);
            }
            self.facts = saved;
        }
        fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
            if call.method == "set_detached" {
                self.writes += 1;
                if let Some(field) = self_field(&call.receiver) {
                    self.fields.insert(field);
                }
                self.invalid |= !self.facts.frame
                    || self_field(&call.receiver).is_none_or(|f| !self.facts.unbound.contains(&f));
            }
            visit::visit_expr_method_call(self, call);
        }
    }
    let mut scan = Scan {
        ctx,
        facts: Authority::default(),
        writes: 0,
        fields: Default::default(),
        invalid: false,
    };
    scan.visit_block(&prepare.block);
    if scan.writes == 0 || scan.invalid {
        return Err(
            "fallback writer lacks the receiving explicit frame and matching unbound field guard"
                .into(),
        );
    }
    if !scan.fields.is_subset(&derived_fields(&ast, widget)) {
        return Err("missing real derived geometry binding".into());
    }
    Ok(())
}
#[test]
fn preparation_guard_checks_the_receiver_and_the_writer_path() {
    let source = |body: &str| {
        format!("impl Widget for Probe {{ fn geometry(&self) {{ GeometryMount::derived(&self.output, f); }} fn prepare_geometry(&self, ctx: &GeometryCtx, bounds: Rect) {{ {body} }} }}")
    };
    let live = "if ctx.detached_frame().is_some() && !self.output.is_reactive() { self.output.set_detached(value); }";
    assert!(explicit_unbound_preparation(&source(live), "Probe").is_ok());
    for body in ["self.output.set_detached(value);",
        "if other.detached_frame().is_some() && !self.output.is_reactive() { self.output.set_detached(value); }",
        "if ctx.detached_frame().is_some() && !other.output.is_reactive() { self.output.set_detached(value); }",
        "if ctx.detached_frame().is_some() && !self.other.is_reactive() { self.output.set_detached(value); }",
        "if ctx.detached_frame().is_some() {} if !self.output.is_reactive() { self.output.set_detached(value); }",
        "if ctx.detached_frame().is_some() || true { self.output.set_detached(value); }"] {
        assert!(explicit_unbound_preparation(&source(body), "Probe").is_err(), "accepted {body}");
    }
    for body in ["if let Some(frame) = ctx.detached_frame().filter(|_| !self.output.is_reactive()) { self.output.set_detached(value); }",
        "if ctx.detached_frame().is_some() { if self.output.is_reactive() { return; } self.output.set_detached(value); }"] {
        assert!(explicit_unbound_preparation(&source(body), "Probe").is_ok());
    }
    assert!(explicit_unbound_preparation(
        &source(live).replace("GeometryMount::derived", "unrelated::derived"),
        "Probe"
    )
    .is_err());
    assert!(explicit_unbound_preparation(
        &source(live).replace("derived(&self.output", "derived(&self.other"),
        "Probe"
    )
    .is_err());
}
#[test]
fn derived_rendering_templates_keep_explicit_transient_preparation() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for (file, widget) in [
        ("number/mod.rs", "NumberField"),
        ("calendar_view.rs", "CalendarView"),
        ("color_picker.rs", "ColorPicker"),
        ("breadcrumb.rs", "Breadcrumb"),
    ] {
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        assert!(
            explicit_unbound_preparation(&source, widget).is_ok(),
            "{widget}: {:?}",
            explicit_unbound_preparation(&source, widget)
        );
    }
}
