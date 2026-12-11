use syn::visit::{self, Visit};

fn ident(expr: &syn::Expr, name: &str) -> bool {
    matches!(expr, syn::Expr::Path(p) if p.qself.is_none() && p.path.is_ident(name))
}
fn owner(expr: &syn::Expr) -> bool {
    matches!(expr, syn::Expr::Field(f) if ident(&f.base,"self") && matches!(&f.member,syn::Member::Named(n) if n=="layout_bounds"))
}
fn owner_lift(expr: &syn::Expr, origin: &str) -> bool {
    match expr {
        syn::Expr::MethodCall(m) => {
            m.method == "to_committed"
                && owner(&m.receiver)
                && m.args.len() == 1
                && ident(&m.args[0], origin)
        }
        syn::Expr::Call(c) => {
            let syn::Expr::Path(path) = &*c.func else {
                return false;
            };
            let names: Vec<_> = path
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if path.qself.is_some()
                || names != ["crate", "prepared_paint", "point"]
                || c.args.len() != 4
            {
                return false;
            }
            ident(&c.args[0], "ctx")
                && matches!(&c.args[1],syn::Expr::Reference(r) if r.mutability.is_none() && owner(&r.expr))
                && matches!(&c.args[2],syn::Expr::MethodCall(m) if m.method=="is_bound" && m.args.is_empty() && owner(&m.receiver))
                && ident(&c.args[3], origin)
        }
        _ => false,
    }
}
fn actual_paint_lift(source: &str, origin: &str) -> bool {
    let file = syn::parse_file(source).unwrap();
    struct Reader<'a> {
        origin: &'a str,
        found: usize,
    }
    impl<'ast> Visit<'ast> for Reader<'_> {
        fn visit_local(&mut self, local: &'ast syn::Local) {
            if matches!(&local.pat,syn::Pat::Ident(p) if p.ident==self.origin)
                && local
                    .init
                    .as_ref()
                    .is_some_and(|i| owner_lift(&i.expr, self.origin))
            {
                self.found += 1;
            }
            visit::visit_local(self, local);
        }
    }
    let mut reader = Reader { origin, found: 0 };
    for item in &file.items {
        let syn::Item::Impl(item) = item else {
            continue;
        };
        if item
            .trait_
            .as_ref()
            .is_none_or(|(_, p, _)| p.segments.last().is_none_or(|s| s.ident != "Renderable"))
        {
            continue;
        }
        for item in &item.items {
            if let syn::ImplItem::Fn(method) = item {
                if method.sig.ident == "paint" {
                    reader.visit_block(&method.block);
                }
            }
        }
    }
    reader.found == 1
}
fn point_dispatcher(source: &str) -> Option<String> {
    // Top-level token stream: comments/string contents cannot supply a function.
    let tokens: Vec<_> = source
        .parse::<proc_macro2::TokenStream>()
        .ok()?
        .into_iter()
        .collect();
    let starts: Vec<_> = (0..tokens.len().saturating_sub(1))
        .filter(|&i| {
            matches!(&tokens[i],proc_macro2::TokenTree::Ident(n) if n=="fn")
                && matches!(&tokens[i+1],proc_macro2::TokenTree::Ident(n) if n=="point")
        })
        .collect();
    if starts.len() != 1 {
        return None;
    }
    let start = starts[0];
    let end=(start..tokens.len()).find(|&i|
        matches!(&tokens[i],proc_macro2::TokenTree::Group(g) if g.delimiter()==proc_macro2::Delimiter::Brace))?;
    Some(
        tokens[start..=end]
            .iter()
            .cloned()
            .collect::<proc_macro2::TokenStream>()
            .to_string(),
    )
}
const REQUIRED_POINT: &str = "fn point(ctx: &PaintCtx<'_>, bounds: &GeometryBounds, is_reactive: bool, point: Point<Local>) -> Point<Committed> { if is_reactive { bounds.to_committed(point) } else { ctx.detached_frame().expect(UNPREPARED_GEOMETRY_MSG).to_committed(point) } }";
fn exact_point_dispatcher(source: &str) -> bool {
    // Token for token, but for rustfmt's trailing comma after the last parameter.
    let norm = |s: String| s.replace(", )", ")").replace(",)", ")");
    point_dispatcher(source)
        .is_some_and(|actual| Some(norm(actual)) == point_dispatcher(REQUIRED_POINT).map(norm))
}

#[test]
fn prepared_editor_origins_are_local_and_lifted_at_real_readers() {
    let dispatcher = include_str!("../../src/prepared_paint.rs");
    assert!(exact_point_dispatcher(dispatcher),"shared dispatcher must use the current bound owner or require the explicit detached allocation, with Local→Committed types and no fallback");
    // w6-04a2a: the four `Prepared*` structs are ONE `PreparedEditor` in
    // `editor/mod.rs`, with ONE stored origin (`origin`; the content anchor is
    // derived from it and the content scroll).
    let substrate = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/editor/mod.rs"),
    )
    .unwrap();
    struct Fields(usize);
    impl<'a> Visit<'a> for Fields {
        fn visit_item_struct(&mut self, item: &'a syn::ItemStruct) {
            if item.ident.to_string().starts_with("Prepared") {
                for field in &item.fields {
                    if field
                        .ident
                        .as_ref()
                        .is_some_and(|n| n == "origin" || n.to_string().ends_with("_origin"))
                    {
                        let syn::Type::Path(ty) = &field.ty else {
                            panic!("origin must be Point<Local>")
                        };
                        let point = ty.path.segments.last().unwrap();
                        assert_eq!(point.ident, "Point");
                        let syn::PathArguments::AngleBracketed(args) = &point.arguments else {
                            panic!("explicit Local marker required")
                        };
                        let Some(syn::GenericArgument::Type(syn::Type::Path(marker))) =
                            args.args.first()
                        else {
                            panic!("Local marker required")
                        };
                        assert!(
                            marker.path.is_ident("Local"),
                            "stored editor origins must be Local"
                        );
                        self.0 += 1;
                    }
                }
            }
            visit::visit_item_struct(self, item);
        }
    }
    let mut fields = Fields(0);
    fields.visit_file(&syn::parse_file(&substrate).unwrap());
    assert_eq!(
        fields.0, 1,
        "PreparedEditor stores ONE origin (`origin`), Local"
    );
    for name in [
        "text_field",
        "text_area",
        "rich_text_field",
        "rich_text_area",
    ] {
        let source = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("src/{name}.rs")),
        )
        .unwrap();
        let origin = if name == "text_area" {
            "content_origin"
        } else {
            "text_origin"
        };
        assert!(
            actual_paint_lift(&source, origin),
            "actual paint consumer must lift through current owner or explicit transient frame"
        );
    }
}

#[test]
fn actual_editor_lift_rejects_wrong_owner_mode_and_comment_decoys() {
    let direct="impl Renderable for Editor { fn paint(&self) { let text_origin = self.layout_bounds.to_committed(text_origin); } }";
    let dispatched="impl Renderable for Editor { fn paint(&self) { let text_origin = crate::prepared_paint::point(ctx, &self.layout_bounds, self.layout_bounds.is_bound(), text_origin); } }";
    assert!(actual_paint_lift(direct, "text_origin"));
    assert!(actual_paint_lift(dispatched, "text_origin"));
    for wrong in [
        dispatched.replace("&self.layout_bounds", "&self.other_bounds"),
        dispatched.replace("self.layout_bounds.is_bound()", "false"),
        dispatched.replace(
            "self.layout_bounds.is_bound()",
            "self.other_bounds.is_bound()",
        ),
        dispatched.replace("point(ctx,", "point(other_ctx,"),
        dispatched.replace(", text_origin);", ", other_origin);"),
        dispatched.replace("fn paint", "fn unrelated"),
        format!("// {direct}\nimpl Renderable for Editor {{ fn paint(&self) {{}} }}"),
    ] {
        assert!(
            !actual_paint_lift(&wrong, "text_origin"),
            "wrong paint lift accepted: {wrong}"
        );
    }
}
#[test]
fn shared_point_dispatcher_rejects_fallbacks_wrong_space_and_owner() {
    assert!(exact_point_dispatcher(include_str!(
        "../../src/prepared_paint.rs"
    )));
    for wrong in [
        REQUIRED_POINT.replace("if is_reactive", "if true"),
        REQUIRED_POINT.replace("bounds.to_committed(point)", "point"),
        REQUIRED_POINT.replace(".expect(UNPREPARED_GEOMETRY_MSG)", ".unwrap_or_default()"),
        REQUIRED_POINT.replace("Point<Local>", "Point<Committed>"),
        REQUIRED_POINT.replace("ctx.detached_frame()", "other.detached_frame()"),
        format!("// {REQUIRED_POINT}\n"),
    ] {
        assert!(
            !exact_point_dispatcher(&wrong),
            "unsafe point dispatcher accepted: {wrong}"
        );
    }
}
