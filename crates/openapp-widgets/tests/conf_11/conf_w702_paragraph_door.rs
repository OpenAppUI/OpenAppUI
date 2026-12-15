//! Syntax arm: the native shaper and recorded paths share one private decision.
use syn::visit::Visit;
#[derive(Default)]
struct Calls {
    decision: usize,
    bypass: bool,
    delegate: bool,
    recorded_delegate: bool,
}
impl<'ast> Visit<'ast> for Calls {
    fn visit_expr_call(&mut self, e: &'ast syn::ExprCall) {
        if let syn::Expr::Path(p) = e.func.as_ref() {
            self.decision += usize::from(
                p.path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == "paragraph_origin"),
            );
        }
        syn::visit::visit_expr_call(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'ast syn::ExprMethodCall) {
        self.bypass |= e.method == "paint";
        self.delegate |= e.method == "draw_paragraph";
        self.recorded_delegate |= e.method == "draw_recorded_paragraph";
        syn::visit::visit_expr_method_call(self, e);
    }
}
fn gaps(source: &str) -> Vec<String> {
    let file = syn::parse_file(source).unwrap();
    let mut gaps = Vec::new();
    let mut helper = 0;
    let mut routes = std::collections::BTreeSet::new();
    for item in &file.items {
        if let syn::Item::Fn(f) = item {
            if f.sig.ident == "paragraph_origin" {
                helper += 1;
                assert!(
                    matches!(f.vis, syn::Visibility::Inherited),
                    "the decision is private"
                );
            }
        }
        if let syn::Item::Impl(i) = item {
            if i.trait_
                .as_ref()
                .is_some_and(|(_, p, _)| p.segments.last().is_some_and(|s| s.ident == "Painter"))
            {
                for member in &i.items {
                    if let syn::ImplItem::Fn(f) = member {
                        let mut c = Calls::default();
                        c.visit_block(&f.block);
                        let name = f.sig.ident.to_string();
                        if matches!(
                            name.as_str(),
                            "draw_paragraph" | "draw_recorded_paragraph" | "draw_paragraph_cached"
                        ) {
                            routes.insert(name.clone());
                        }
                        // The borrowed route delegates once to immutable replay; only that
                        // terminal calls the decision, so double snapping and bypass fail.
                        if name == "draw_recorded_paragraph"
                            && (c.decision != 1 || c.delegate || c.recorded_delegate || c.bypass)
                        {
                            gaps.push(name.clone());
                        }
                        if name == "draw_paragraph"
                            && (c.decision != 0 || !c.recorded_delegate || c.delegate || c.bypass)
                        {
                            gaps.push(name.clone());
                        }
                        if name == "draw_paragraph_cached" && (c.bypass || !c.delegate) {
                            gaps.push("cached paragraph bypass".into());
                        }
                    }
                }
            }
        }
    }
    if routes.len() != 3 {
        gaps.push(format!("missing paragraph routes: {routes:?}"));
    }
    if helper != 1 {
        gaps.push(format!("private paragraph decision count{helper}"));
    }
    gaps
}
#[test]
fn no_native_paragraph_route_bypasses_the_private_origin_decision() {
    let source = include_str!("../../../openapp-paint/src/skia/painter.rs");
    assert!(
        gaps(source).is_empty(),
        "paragraph routes: {:?}",
        gaps(source)
    );
    let trait_source = include_str!("../../../openapp-paint/src/painter.rs");
    let trait_file = syn::parse_file(trait_source).unwrap();
    let route = trait_file
        .items
        .iter()
        .find_map(|item| {
            if let syn::Item::Trait(t) = item {
                t.items.iter().find_map(|member| {
                    if let syn::TraitItem::Fn(f) = member {
                        (f.sig.ident == "draw_recorded_paragraph_cached").then_some(f)
                    } else {
                        None
                    }
                })
            } else {
                None
            }
        })
        .expect("the fourth, inherited recorded-cache route");
    let mut calls = Calls::default();
    calls.visit_block(route.default.as_ref().expect("recorded-cache default body"));
    assert!(
        calls.recorded_delegate && !calls.delegate && !calls.bypass && calls.decision == 0,
        "the inherited cache route delegates to the same terminal"
    );
}
#[test]
fn comments_cannot_fake_the_origin_decision_and_a_cache_hit_cannot_paint_directly() {
    let good="fn paragraph_origin(){} impl Painter for Backend {fn draw_paragraph(){self.draw_recorded_paragraph();} fn draw_recorded_paragraph(){paragraph_origin();} fn draw_paragraph_cached(){self.draw_paragraph();}}";
    assert!(gaps(good).is_empty());
    assert!(!gaps(&good.replace("paragraph_origin();", "/* paragraph_origin(); */")).is_empty());
    assert!(!gaps(&good.replace("self.draw_paragraph();", "cached.paint();")).is_empty());
    assert!(
        !gaps(&good.replace(
            "self.draw_recorded_paragraph();",
            "paragraph_origin(); self.draw_recorded_paragraph();"
        ))
        .is_empty(),
        "double snapping must fail"
    );
    assert!(
        !gaps(&good.replace("paragraph_origin();", "self.draw_paragraph();")).is_empty(),
        "a route cycle must fail"
    );
}

#[derive(Default)]
struct Snap {
    edge: bool,
    origin: bool,
}
impl<'ast> Visit<'ast> for Snap {
    fn visit_expr_method_call(&mut self, e: &'ast syn::ExprMethodCall) {
        self.edge |= e.method == "snap_edge";
        self.origin |= e.method == "origin_in";
        syn::visit::visit_expr_method_call(self, e);
    }
}
fn local_snap_gaps(source: &str) -> Vec<String> {
    let file = syn::parse_file(source).unwrap();
    let mut helpers = std::collections::BTreeSet::new();
    for item in &file.items {
        if let syn::Item::Fn(f) = item {
            let mut s = Snap::default();
            s.visit_block(&f.block);
            if s.edge {
                helpers.insert(f.sig.ident.to_string());
            }
        }
    }
    struct Uses<'a> {
        helpers: &'a std::collections::BTreeSet<String>,
        gaps: Vec<String>,
    }
    impl<'ast> Visit<'ast> for Uses<'_> {
        fn visit_expr_call(&mut self, e: &'ast syn::ExprCall) {
            if let syn::Expr::Path(p) = e.func.as_ref() {
                if let Some(name) = p.path.segments.last() {
                    if self.helpers.contains(&name.ident.to_string()) {
                        let mut s = Snap::default();
                        for arg in &e.args {
                            s.visit_expr(arg);
                        }
                        if s.origin {
                            self.gaps.push(name.ident.to_string());
                        }
                    }
                }
            }
            syn::visit::visit_expr_call(self, e);
        }
    }
    let mut uses = Uses {
        helpers: &helpers,
        gaps: Vec::new(),
    };
    uses.visit_file(&file);
    uses.gaps
}
#[test]
fn stock_text_origins_do_not_call_a_widget_local_snap_helper() {
    fn visit(directory: &std::path::Path, failures: &mut Vec<String>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let p = entry.unwrap().path();
            if p.is_dir() {
                visit(&p, failures);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let gaps = local_snap_gaps(&std::fs::read_to_string(&p).unwrap());
                if !gaps.is_empty() {
                    failures.push(format!("{}: {gaps:?}", p.display()));
                }
            }
        }
    }
    let mut failures = Vec::new();
    visit(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut failures,
    );
    assert!(
        failures.is_empty(),
        "widget text snap helpers:\n{}",
        failures.join("\n")
    );
}
#[test]
fn an_icon_center_is_not_a_text_origin_and_a_text_snap_cannot_hide_in_comments() {
    let source =
        "fn snap(ctx:Ctx,p:Point){ctx.snap_edge(p.x);} fn paint(){snap(ctx,para.origin_in(rect));}";
    assert_eq!(local_snap_gaps(source), vec!["snap"]);
    assert!(local_snap_gaps(&source.replace("para.origin_in(rect)", "Point::new(x,y)")).is_empty());
    assert!(
        local_snap_gaps(&source.replace("ctx.snap_edge(p.x);", "/* ctx.snap_edge(p.x); */"))
            .is_empty()
    );
}
