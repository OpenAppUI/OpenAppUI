//! w6-02 architecture witnesses: inspect executable syntax, never comments.
use syn::{
    visit::{self, Visit},
    Expr, ImplItemFn, ItemFn, ItemMod,
};

#[derive(Default, Debug)]
struct Census {
    constructors: usize,
    fallback: usize,
    empty_previous: usize,
    rounds: usize,
    copied_test_doors: Vec<String>,
    literal_kind: usize,
    editor_stamp_loop: usize,
    in_editor: bool,
    in_overlay_geometry: bool,
}
fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && a.meta.require_list().is_ok_and(|m| {
                let s = m.tokens.to_string();
                s == "test" || s.contains("\"__test-support\"")
            })
    })
}
fn token_text(tokens: proc_macro2::TokenStream) -> String {
    tokens.to_string().split_whitespace().collect()
}
impl<'ast> Visit<'ast> for Census {
    fn visit_item_mod(&mut self, n: &'ast ItemMod) {
        if !test_only(&n.attrs) {
            visit::visit_item_mod(self, n);
        }
    }
    fn visit_item_fn(&mut self, n: &'ast ItemFn) {
        if !test_only(&n.attrs) {
            visit::visit_item_fn(self, n);
        }
    }
    fn visit_impl_item_fn(&mut self, n: &'ast ImplItemFn) {
        let name = n.sig.ident.to_string();
        if name == "shadow_reconcile_for_test" || name == "shadow_solve_for_test" {
            self.copied_test_doors.push(name.clone());
        }
        if test_only(&n.attrs) {
            return;
        }
        let old = self.in_editor;
        self.in_editor = name == "anchor_grid_editors";
        let old_overlay = self.in_overlay_geometry;
        self.in_overlay_geometry = name == "prepare_overlay_geometry";
        visit::visit_impl_item_fn(self, n);
        self.in_editor = old;
        self.in_overlay_geometry = old_overlay;
    }
    fn visit_expr_call(&mut self, n: &'ast syn::ExprCall) {
        if let Expr::Path(p) = &*n.func {
            let segments: Vec<_> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if segments.ends_with(&["ShadowTree".into(), "new".into()]) {
                self.constructors += 1;
            }
            if self.in_overlay_geometry && segments.ends_with(&["TaffyTree".into(), "new".into()]) {
                self.fallback += 1;
            }
        }
        visit::visit_expr_call(self, n);
    }
    fn visit_expr_method_call(&mut self, n: &'ast syn::ExprMethodCall) {
        if n.method == "absolute_rects_pruned"
            && n.args.first().is_some_and(|a| {
                let Expr::Reference(r) = a else {
                    return false;
                };
                let Expr::Call(c) = &*r.expr else {
                    return false;
                };
                let Expr::Path(p) = &*c.func else {
                    return false;
                };
                let ids: Vec<_> = p
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                ids.ends_with(&["WidgetBounds".into(), "new".into()])
            })
        {
            self.empty_previous += 1;
        }
        visit::visit_expr_method_call(self, n);
    }
    fn visit_expr_for_loop(&mut self, n: &'ast syn::ExprForLoop) {
        if matches!(&*n.pat, syn::Pat::Ident(p) if p.ident == "_fp_round") {
            self.rounds += 1;
        }
        if self.in_editor && matches!(&*n.expr, Expr::Path(p) if p.path.is_ident("subtree")) {
            self.editor_stamp_loop += 1;
        }
        visit::visit_expr_for_loop(self, n);
    }
    fn visit_macro(&mut self, n: &'ast syn::Macro) {
        let t = token_text(n.tokens.clone());
        if t.contains("\"layout::solve\"") && t.contains("\"root_kind\"=>\"window\"") {
            self.literal_kind += 1;
        }
        visit::visit_macro(self, n);
    }
}
fn census(source: &str) -> Census {
    let mut c = Census::default();
    c.visit_file(&syn::parse_file(source).unwrap());
    c
}
fn runtime() -> Census {
    census(include_str!("../../src/runtime.rs"))
}
#[test]
fn one_persistent_tree_constructor() {
    assert_eq!(
        runtime().constructors,
        1,
        "RootLayout owns the single production ShadowTree construction site"
    );
}
#[test]
fn popup_has_no_fallback_engine() {
    assert_eq!(
        runtime().fallback,
        0,
        "zero intrinsic size must not select a second layout engine"
    );
}
#[test]
fn commits_use_previous_root_bounds() {
    assert_eq!(
        runtime().empty_previous,
        0,
        "RootLayout retains its previous local rectangles"
    );
}
fn rust_sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}
#[test]
fn trace_root_kind_is_not_a_window_literal() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let mut files = Vec::new();
    for name in ["openapp-widget", "openapp-devtools"] {
        rust_sources(&crates.join(name).join("src"), &mut files);
    }
    let failures: Vec<_> = files
        .iter()
        .filter_map(|p| {
            let count = census(&std::fs::read_to_string(p).unwrap()).literal_kind;
            (count != 0).then(|| (p.display().to_string(), count))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "derive solve span kinds from root values: {failures:?}"
    );
}
#[test]
fn one_placement_fixed_point() {
    assert_eq!(
        census(include_str!("../../src/shadow.rs")).rounds,
        1,
        "connected and detached roots use one placement body"
    );
}
#[test]
fn one_test_solve_door() {
    assert!(
        runtime().copied_test_doors.is_empty(),
        "copied pipelines: {:?}",
        runtime().copied_test_doors
    );
}
#[test]
fn grid_editor_descendants_are_solved() {
    assert_eq!(
        runtime().editor_stamp_loop,
        0,
        "the editor root is anchored, descendants are laid out"
    );
}
#[test]
fn parser_controls_ignore_comments_strings_and_test_module() {
    let c = census(
        r#"// ShadowTree::new()
        fn production() { let _ = "ShadowTree::new()"; let _ = crate::shadow::ShadowTree::new(); }
        #[cfg(test)] mod tests { fn fake() { let _ = ShadowTree::new(); } }
        impl Runtime { #[cfg(feature = "__test-support")] fn helper(&self) { let _ = ShadowTree::new(); } }
    "#,
    );
    assert_eq!(c.constructors, 1);
}
#[test]
fn parser_controls_detect_qualified_generic_fallback_and_empty_commit() {
    let c = census("impl Runtime { fn prepare_overlay_geometry(&mut self) { let _ = taffy::TaffyTree::<crate::WindowNodeCtx>::new(); shadow.absolute_rects_pruned(&crate::WidgetBounds::new(), arena); } }");
    assert_eq!((c.fallback, c.empty_previous), (1, 1));
}

#[test]
fn parser_controls_keep_both_overlay_engines_and_exclude_ordinary_runtime_tree() {
    let c = census(
        r#"impl Runtime {
        fn new() { let _ = taffy::TaffyTree::<crate::WindowNodeCtx>::new(); }
        fn prepare_overlay_geometry(&mut self) {
            if find_bar { let _ = taffy::TaffyTree::<crate::WindowNodeCtx>::new(); }
            else { let popup_fallback = || taffy::TaffyTree::<crate::WindowNodeCtx>::new(); }
        }
        fn ordinary_layout() { let _ = taffy::TaffyTree::new(); }
    }"#,
    );
    assert_eq!(
        c.fallback, 2,
        "both FindBar and popup branches are retired engines"
    );
    let c = census(
        "impl Runtime { fn new() { let _ = taffy::TaffyTree::<crate::WindowNodeCtx>::new(); } }",
    );
    assert_eq!(
        c.fallback, 0,
        "the ordinary Runtime tree is outside this fallback obligation"
    );
}
