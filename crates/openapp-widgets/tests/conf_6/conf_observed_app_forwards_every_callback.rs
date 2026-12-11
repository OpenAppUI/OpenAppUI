//! The actual-frame observer must not silently inherit a new App default.
use std::collections::{BTreeMap, BTreeSet};
use syn::visit::{self, Visit};

fn inner_receiver(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::Reference(expr) => inner_receiver(&expr.expr),
        syn::Expr::Paren(expr) => inner_receiver(&expr.expr),
        syn::Expr::Group(expr) => inner_receiver(&expr.expr),
        syn::Expr::Field(field) => {
            matches!(&field.member, syn::Member::Named(name) if name == "inner")
                && matches!(&*field.base, syn::Expr::Path(path) if path.path.is_ident("self"))
        }
        _ => false,
    }
}
struct Calls<'a> {
    method: &'a str,
    matching: usize,
}
impl<'ast> Visit<'ast> for Calls<'_> {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == self.method && inner_receiver(&call.receiver) {
            self.matching += 1;
        }
        visit::visit_expr_method_call(self, call);
    }
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = &*call.func {
            let segments = &path.path.segments;
            let widget_app = path.qself.as_ref().is_some_and(|q|
                matches!(&*q.ty, syn::Type::Path(ty) if ty.path.segments.last().is_some_and(|s| s.ident == "WidgetApp")));
            let app_method = segments.last().is_some_and(|s| s.ident == self.method)
                && segments
                    .iter()
                    .rev()
                    .nth(1)
                    .is_some_and(|s| s.ident == "App");
            if widget_app && app_method && call.args.first().is_some_and(inner_receiver) {
                self.matching += 1;
            }
        }
        visit::visit_expr_call(self, call);
    }
}
fn audit(app_source: &str, wrapper_source: &str) -> Result<(), String> {
    let platform = syn::parse_file(app_source).map_err(|e| e.to_string())?;
    let traits: Vec<_> = platform
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Trait(item) if item.ident == "App" => Some(item),
            _ => None,
        })
        .collect();
    if traits.len() != 1 {
        return Err(format!(
            "expected one actual App trait, got {}",
            traits.len()
        ));
    }
    let expected: BTreeSet<_> = traits[0]
        .items
        .iter()
        .filter_map(|item| match item {
            syn::TraitItem::Fn(method) => Some(method.sig.ident.to_string()),
            _ => None,
        })
        .collect();
    if expected.is_empty() {
        return Err("App method census is empty".into());
    }
    let wrapper = syn::parse_file(wrapper_source).map_err(|e| e.to_string())?;
    let impls: Vec<_> = wrapper.items.iter().filter_map(|item| match item {
        syn::Item::Impl(item) if item.trait_.as_ref().is_some_and(|(_, path, _)| path.segments.last().is_some_and(|s| s.ident == "App"))
            && matches!(&*item.self_ty, syn::Type::Path(ty) if ty.path.is_ident("ObservedTranslationApp")) => Some(item),
        _ => None,
    }).collect();
    if impls.len() != 1 {
        return Err(format!(
            "expected one actual wrapper App impl, got {}",
            impls.len()
        ));
    }
    let mut actual = BTreeMap::new();
    for item in &impls[0].items {
        if let syn::ImplItem::Fn(method) = item {
            let name = method.sig.ident.to_string();
            let mut calls = Calls {
                method: &name,
                matching: 0,
            };
            calls.visit_block(&method.block);
            if actual.insert(name.clone(), calls.matching).is_some() {
                return Err(format!("duplicate wrapper method {name}"));
            }
        }
    }
    if expected != actual.keys().cloned().collect() {
        return Err(format!(
            "App callbacks {expected:?} differ from wrapper callbacks {:?}",
            actual.keys()
        ));
    }
    for (name, count) in actual {
        if count != 1 {
            return Err(format!(
                "{name} forwards inner.{name} {count} times, expected exactly once"
            ));
        }
    }
    Ok(())
}
#[test]
fn observed_app_forwards_every_actual_app_callback_once() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let app = std::fs::read_to_string(root.join("../openapp-platform/src/app.rs")).unwrap();
    let wrapper =
        std::fs::read_to_string(root.join("tests/support/observed_translation_app.rs")).unwrap();
    audit(&app, &wrapper).unwrap();
}
const TRAIT: &str = "trait App { fn draw(&mut self) {} fn clear_color(&self) {} }";
const GOOD: &str = "impl App for ObservedTranslationApp { fn draw(&mut self) { <WidgetApp as App>::draw(&mut self.inner); } fn clear_color(&self) { <WidgetApp as App>::clear_color(&self.inner); } }";
#[test]
fn forwarding_ast_accepts_actual_ufcs_and_ignores_comment_and_string_calls() {
    let source = GOOD.replace(
        "<WidgetApp as App>::draw",
        "let _ = \"self.inner.draw()\"; /* self.inner.draw(); */ <WidgetApp as App>::draw",
    );
    audit(TRAIT, &source).unwrap();
}
#[test]
fn forwarding_ast_rejects_an_omitted_new_default_callback() {
    assert!(audit(
        "trait App { fn draw(&mut self) {} fn clear_color(&self) {} fn newly_defaulted(&self) {} }",
        GOOD
    )
    .is_err());
}
#[test]
fn forwarding_ast_rejects_duplicate_forwarding_including_draw() {
    assert!(audit(
        TRAIT,
        &GOOD.replace(
            "<WidgetApp as App>::draw(&mut self.inner);",
            "self.inner.draw(); <WidgetApp as App>::draw(&mut self.inner);"
        )
    )
    .is_err());
}
#[test]
fn forwarding_ast_rejects_wrong_receiver_wrong_method_and_string_only() {
    for body in [
        "self.other.clear_color();",
        "self.inner.draw();",
        "let _ = \"self.inner.clear_color()\";",
    ] {
        assert!(audit(
            TRAIT,
            &GOOD.replace("<WidgetApp as App>::clear_color(&self.inner);", body)
        )
        .is_err());
    }
}
