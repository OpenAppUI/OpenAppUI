//! Structural consumers receive the actual resolved cascade, never a widget copy.
use std::{fs, path::PathBuf};
fn source(relative: &str) -> syn::File {
    syn::parse_file(
        &fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative)).unwrap(),
    )
    .unwrap()
}
fn has_cascade_arg(f: &syn::Signature) -> bool {
    f.inputs.iter().any(|arg| {let syn::FnArg::Typed(arg)=arg else{return false};
        let syn::Type::Reference(r)=&*arg.ty else{return false};
        matches!(&*r.elem,syn::Type::Path(p) if p.path.segments.last().is_some_and(|s|s.ident=="ComputedStyle"))})
}
#[test]
fn actual_structural_trait_borrows_computed_style_and_tab_has_no_bridge() {
    let ast = source("../openapp-widget/src/widget.rs");
    let signature = ast
        .items
        .iter()
        .filter_map(|i| {
            if let syn::Item::Trait(t) = i {
                Some(t)
            } else {
                None
            }
        })
        .flat_map(|t| &t.items)
        .find_map(|i| match i {
            syn::TraitItem::Fn(f) if f.sig.ident == "structural_placement" => Some(&f.sig),
            _ => None,
        })
        .unwrap();
    assert!(
        has_cascade_arg(signature),
        "real Widget structural callback lacks borrowed resolved cascade"
    );
    let ast = source("src/tab_panel.rs");
    let tab = ast
        .items
        .iter()
        .find_map(|i| match i {
            syn::Item::Struct(s) if s.ident == "TabPanel" => Some(s),
            _ => None,
        })
        .unwrap();
    for field in &tab.fields {
        if let Some(name) = &field.ident {
            assert!(
                name != "prepared_typography" && name != "prepared_label_font",
                "Tab still stores first-solve style bridge {name}"
            );
        }
    }
}
#[test]
fn borrowed_cascade_signature_control_rejects_old_owned_and_comment_shapes() {
    for body in [
        "fn f(&self,d:Direction,size:Size)",
        "fn f(&self,cascade:ComputedStyle)",
        "fn f(&self /* cascade: &ComputedStyle */)",
    ] {
        assert!(!has_cascade_arg(&syn::parse_str(body).unwrap()));
    }
    assert!(has_cascade_arg(
        &syn::parse_str("fn f(&self,cascade:&openapp_style::ComputedStyle)").unwrap()
    ));
}
#[test]
fn actual_shadow_reconcile_and_structural_path_share_cascade_selection() {
    use syn::visit::{self, Visit};
    #[derive(Default)]
    struct Calls {
        selector: usize,
        dispatch: usize,
    }
    impl<'a> Visit<'a> for Calls {
        fn visit_expr_call(&mut self, e: &'a syn::ExprCall) {
            if matches!(&*e.func,syn::Expr::Path(p) if p.path.segments.last().is_some_and(|s|s.ident=="resolved_node_cascade"))
            {
                self.selector += 1;
            }
            visit::visit_expr_call(self, e);
        }
        fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
            if e.method == "structural_placement" {
                assert_eq!(e.args.len(), 4);
                assert!(
                    matches!(&e.args[1],syn::Expr::Path(p) if p.path.is_ident("cascade")),
                    "actual dispatch must pass selected cascade"
                );
                self.dispatch += 1;
            }
            visit::visit_expr_method_call(self, e);
        }
    }
    let mut calls = Calls::default();
    calls.visit_file(&source("../openapp-widget/src/shadow.rs"));
    assert_eq!(
        calls.selector, 2,
        "reconcile and placement must use the same lookup"
    );
    assert_eq!(
        calls.dispatch, 1,
        "one structural dispatch owns normal and hidden-reveal retries"
    );
}
