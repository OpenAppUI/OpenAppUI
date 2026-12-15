//! Source oracle for the allocation width, not unrelated intrinsic preferred sizes.
use syn::visit::{self, Visit};
fn body(source: &str, name: &str) -> Option<syn::Block> {
    let file = syn::parse_file(source).ok()?;
    file.items.into_iter().find_map(|item| match item {
        syn::Item::Fn(f) if f.sig.ident == name => Some(*f.block),
        syn::Item::Impl(i) => i.items.into_iter().find_map(|item| match item {
            syn::ImplItem::Fn(f) if f.sig.ident == name => Some(f.block),
            _ => None,
        }),
        _ => None,
    })
}
fn clamp(expr: &syn::Expr) -> bool {
    matches!(expr,syn::Expr::Call(c) if c.args.len()==3 && matches!(c.func.as_ref(),syn::Expr::Path(p)
        if p.path.segments.iter().map(|s|s.ident.to_string()).collect::<Vec<_>>()==["crate","window_overlay","overlay_width_in"]))
}
#[derive(Default)]
struct WidthUse {
    definitions: usize,
    resolved: usize,
    fields: usize,
    bad_fields: usize,
    toast: bool,
}
impl<'ast> Visit<'ast> for WidthUse {
    fn visit_local(&mut self, local: &'ast syn::Local) {
        if matches!(&local.pat,syn::Pat::Ident(p) if p.ident=="width") {
            self.definitions += 1;
            if local.init.as_ref().is_some_and(|i| if self.toast {
                matches!(i.expr.as_ref(),syn::Expr::MethodCall(c) if c.method=="toast_width" && c.args.len()==1
                    && matches!(c.receiver.as_ref(),syn::Expr::Path(p) if p.path.is_ident("self")))
            } else {clamp(&i.expr)}) {self.resolved+=1;}
        }
        visit::visit_local(self, local);
    }
    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        if matches!(&field.member,syn::Member::Named(n) if n=="width") {
            self.fields += 1;
            if !matches!(&field.expr,syn::Expr::Path(p) if p.path.is_ident("width")) {
                self.bad_fields += 1;
            }
        }
        visit::visit_field_value(self, field);
    }
}
fn allocation(source: &str, name: &str, toast: bool) -> bool {
    let Some(body) = body(source, name) else {
        return false;
    };
    let mut use_ = WidthUse {
        toast,
        ..Default::default()
    };
    use_.visit_block(&body);
    (
        use_.definitions,
        use_.resolved,
        use_.fields,
        use_.bad_fields,
    ) == (1, 1, 1, 0)
}
pub(crate) fn findbar_uses_clamped_width(source: &str) -> bool {
    allocation(source, "compute_bar_rect", false)
}
pub(crate) fn toast_uses_clamped_width(source: &str) -> bool {
    let Some(body) = body(source, "toast_width") else {
        return false;
    };
    matches!(body.stmts.last(),Some(syn::Stmt::Expr(expr,None)) if clamp(expr))
        && allocation(source, "toast_rect", true)
}
#[test]
fn width_guard_rejects_actual_allocation_bypass_but_allows_intrinsic_wishes() {
    let find = include_str!("../../src/find_bar.rs");
    let toast = include_str!("../../src/toast.rs");
    assert!(findbar_uses_clamped_width(find));
    assert!(toast_uses_clamped_width(toast));
    let call = "crate::window_overlay::overlay_width_in(viewport.size.width, BAR_WIDTH, sp.margin)";
    assert!(find.contains(call));
    assert!(!findbar_uses_clamped_width(&find.replacen(
        call,
        "BAR_WIDTH",
        1
    )));
    let call = "self.toast_width(viewport.size.width)";
    assert!(toast.contains(call));
    assert!(!toast_uses_clamped_width(&toast.replacen(
        call,
        "ToastQueue::TOAST_WIDTH",
        1
    )));
    // The bypass mutant, in the source's (rustfmt) layout.
    let bypass="size: Size {\n            width,\n            height: compute_bar_height(replace_mode, sp),\n        }";
    assert!(find.contains(bypass));
    assert!(!findbar_uses_clamped_width(&find.replacen(bypass,"size: Size {\n            width: BAR_WIDTH,\n            height: compute_bar_height(replace_mode, sp),\n        }",1)));
    assert!(!findbar_uses_clamped_width(
        "// compute_bar_rect uses overlay_width_in"
    ));
}
