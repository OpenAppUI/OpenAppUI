//! Content inverse orientation stays Content; widget artwork travels Local→Visual.
use std::{fs, path::PathBuf};
use syn::visit::Visit;
fn method(source: &str, name: &str) -> Option<syn::ImplItemFn> {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .find_map(|item| {
            let syn::Item::Impl(i) = item else {
                return None;
            };
            i.items.into_iter().find_map(|i| match i {
                syn::ImplItem::Fn(f) if f.sig.ident == name => Some(f),
                _ => None,
            })
        })
}
fn content_rect(ty: &syn::Type) -> bool {
    let syn::Type::Path(p) = ty else { return false };
    let Some(s) = p.path.segments.last() else {
        return false;
    };
    let syn::PathArguments::AngleBracketed(a) = &s.arguments else {
        return false;
    };
    (s.ident == "Rect" || s.ident == "SpaceRect")
        && a.args.len() == 1
        && matches!(a.args.first(),
        Some(syn::GenericArgument::Type(syn::Type::Path(p))) if p.path.segments.last().is_some_and(|s| s.ident == "Content"))
}
fn typed_inverse(source: &str) -> bool {
    let Some(f) = method(source, "logical_content") else {
        return false;
    };
    let args: Vec<_> = f
        .sig
        .inputs
        .iter()
        .filter_map(|a| match a {
            syn::FnArg::Typed(p) => Some(&*p.ty),
            _ => None,
        })
        .collect();
    args.len() == 2
        && args.into_iter().all(content_rect)
        && matches!(&f.sig.output, syn::ReturnType::Type(_, t) if content_rect(t))
        && f.sig.generics.params.is_empty()
}
#[derive(Default)]
struct Calls {
    inverse: usize,
    legacy: usize,
    ensure_visible: usize,
}
impl<'ast> Visit<'ast> for Calls {
    fn visit_expr_method_call(&mut self, e: &'ast syn::ExprMethodCall) {
        if e.method == "logical_content" {
            self.inverse += 1;
        }
        if e.method == "ensure_visible" {
            self.ensure_visible += 1;
        }
        syn::visit::visit_expr_method_call(self, e);
    }
    fn visit_expr_path(&mut self, e: &'ast syn::ExprPath) {
        if e.path.segments.iter().any(|s| s.ident == "mirror") {
            self.legacy += 1;
        }
        syn::visit::visit_expr_path(self, e);
    }
}
#[test]
fn reveal_uses_dedicated_content_inverse_and_typed_production_boundary() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let locale = fs::read_to_string(root.join("../openapp-geo/src/locale.rs")).unwrap();
    assert!(
        typed_inverse(&locale),
        "logical_content must accept and return Content with no output-marker generic"
    );
    let scroll = fs::read_to_string(root.join("../openapp-widget/src/scroll_viewport.rs")).unwrap();
    let f = method(&scroll, "reveal").expect("the declared viewport owns reveal");
    assert!(
        f.sig
            .inputs
            .iter()
            .any(|arg| matches!(arg, syn::FnArg::Typed(arg) if content_rect(&arg.ty))),
        "reveal consumes a typed Content rectangle"
    );
    let mut calls = Calls::default();
    calls.visit_block(&f.block);
    assert_eq!(
        (calls.inverse, calls.legacy, calls.ensure_visible),
        (1, 0, 1),
        "actual reveal body must invert Content then use the controller reveal"
    );
}
#[test]
fn content_parser_rejects_comment_local_and_arbitrary_marker_controls() {
    assert!(!typed_inverse(
        "// fn logical_content(a: Rect<Content>, b: Rect<Content>) -> Rect<Content> {}"
    ));
    assert!(!typed_inverse(
        "impl D { fn logical_content(self,a:Rect<Local>,b:Rect<Local>)->Rect<Local>{b} }"
    ));
    assert!(!typed_inverse(
        "impl D { fn logical_content<S>(self,a:Rect<S>,b:Rect<S>)->Rect<S>{b} }"
    ));
    assert!(typed_inverse(
        "impl D { fn logical_content(self,a:Rect<Content>,b:Rect<Content>)->Rect<Content>{b} }"
    ));
}
#[test]
fn assigned_widget_bodies_have_no_mirror_or_interaction_bounds_copy() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for name in ["splitter", "scroll", "selectable_row"] {
        let source = fs::read_to_string(root.join(format!("src/{name}.rs"))).unwrap();
        let mut calls = Calls::default();
        calls.visit_file(&syn::parse_file(&source).unwrap());
        assert_eq!(calls.legacy, 0, "legacy mirror calls in {name}");
        assert!(
            method(&source, "interaction_bounds").is_none(),
            "duplicate interaction box in {name}"
        );
    }
}
