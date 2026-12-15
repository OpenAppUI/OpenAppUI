//! w4-13: retired standalone disabled-paint mechanisms live in one testkit helper.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};
#[derive(Default)]
struct Calls(BTreeSet<String>);
impl<'ast> Visit<'ast> for Calls {
    fn visit_expr_call(&mut self, e: &'ast syn::ExprCall) {
        if let syn::Expr::Path(p) = &*e.func {
            self.0
                .insert(p.path.segments.last().unwrap().ident.to_string());
        }
        visit::visit_expr_call(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'ast syn::ExprMethodCall) {
        self.0.insert(e.method.to_string());
        visit::visit_expr_method_call(self, e);
    }
}
fn mechanisms(source: &str) -> Vec<String> {
    #[derive(Default)]
    struct Functions(Vec<String>);
    impl<'ast> Visit<'ast> for Functions {
        fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
            let mut calls = Calls::default();
            calls.visit_block(&f.block);
            let sample_point = f.sig.inputs.iter().any(|a| matches!(a, syn::FnArg::Typed(a)
                if matches!(&*a.ty, syn::Type::Tuple(t) if t.elems.len() == 2 && t.elems.iter().all(|t|
                    matches!(t, syn::Type::Path(p) if p.path.is_ident("i32"))))));
            let build_closure = f.sig.generics.where_clause.as_ref().is_some_and(|clause| {
                clause.predicates.iter().any(|p| {
                    matches!(p, syn::WherePredicate::Type(t)
                    if t.bounds.iter().any(|b| matches!(b, syn::TypeParamBound::Trait(t)
                        if t.path.segments.last().is_some_and(|s| s.ident == "FnOnce"))))
                })
            });
            if sample_point
                && build_closure
                && [
                    "on_main",
                    "read_pixels",
                    "__test_set_pseudo_state_bit",
                    "themed_paint_ctx",
                ]
                .iter()
                .all(|n| calls.0.contains(*n))
            {
                self.0.push(format!(
                    "{}: standalone disabled raster/arena/readback",
                    f.sig.ident
                ));
            }
            if f.block.stmts.len() == 1 {
                if let syn::Stmt::Expr(syn::Expr::Call(call), _) = &f.block.stmts[0] {
                    if let syn::Expr::Path(p) = &*call.func {
                        if p.path
                            .segments
                            .last()
                            .is_some_and(|s| s.ident == "__test_support_reset")
                        {
                            self.0
                                .push(format!("{}: one-line reset wrapper", f.sig.ident));
                        }
                    }
                }
            }
            visit::visit_item_fn(self, f);
        }
    }
    let mut out = Functions::default();
    out.visit_file(&syn::parse_file(source).unwrap());
    out.0
}
fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() && p.file_name().unwrap() != "target" {
            files(&p, out);
        } else if p.extension().is_some_and(|s| s == "rs") {
            out.push(p);
        }
    }
}
#[test]
fn disabled_raster_and_reset_mechanisms_are_not_copied_in_consumers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut paths = Vec::new();
    for name in [
        "openapp-widget",
        "openapp-widgets",
        "openapp-widgets-testkit",
        "openapp-devtools",
    ] {
        files(&root.join("crates").join(name), &mut paths);
    }
    assert!(paths.len() > 100);
    paths.sort();
    let mut found = Vec::new();
    for p in paths {
        let rel = p.strip_prefix(&root).unwrap();
        if rel.starts_with("crates/openapp-widgets-testkit/src") {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        if !text.contains("__test_support_reset") && !text.contains("__test_set_pseudo_state_bit") {
            continue;
        }
        for item in mechanisms(&text) {
            found.push(format!("{}: {item}", rel.display()));
        }
    }
    assert!(
        found.is_empty(),
        "w4-13 duplicated disabled harness / reset wrappers:\n{}",
        found.join("\n")
    );
}
#[test]
fn disabled_detector_finds_renamed_harnesses_but_ignores_delegation_and_prose() {
    let bad = r#"fn renamed<F>(sample: (i32,i32), bits: Bits, build: F) where F: FnOnce(&mut PaintCtx, Rect) { on_main(|| { let ctx = themed_paint_ctx(); arena.__test_set_pseudo_state_bit(id, bits, true); surface.read_pixels(); }); }
        mod inner { fn reset() { openapp_style::__test_support_reset(); } }"#;
    assert_eq!(mechanisms(bad).len(), 2);
    let good = r#"// fn reset() { openapp_style::__test_support_reset(); }
        const DOC: &str = "__test_set_pseudo_state_bit themed_paint_ctx read_pixels";
        fn use_helper() { testkit::sample_disabled_pixel(sample, bits, build); }
        fn meaningful_reset_and_work() { openapp_style::__test_support_reset(); work(); }
        fn render_widget_with_pseudo(theme: Theme, size: Size) -> Surface {
            let ctx = themed_paint_ctx(); arena.__test_set_pseudo_state_bit(id, bits, true); surface.read_pixels(); surface
        }
    "#;
    assert!(mechanisms(good).is_empty());
}
