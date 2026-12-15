//! Canonical direction is a source shared by Runtime, Mapping and mounted geometry.
use std::{fs, path::PathBuf};
#[path = "../support/direction_policy_calls.rs"]
mod direction_policy_calls;
fn read(name: &str) -> syn::File {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src");
    syn::parse_file(&fs::read_to_string(root.join(name)).unwrap()).unwrap()
}
fn field<'a>(file: &'a syn::File, owner: &str, name: &str) -> &'a syn::Type {
    file.items
        .iter()
        .find_map(|item| match item {
            syn::Item::Struct(item) if item.ident == owner => {
                item.fields.iter().find_map(|field| {
                    field
                        .ident
                        .as_ref()
                        .filter(|ident| *ident == name)
                        .map(|_| &field.ty)
                })
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {owner}.{name}"))
}
fn quote_type(ty: &syn::Type) -> String {
    match ty {
        syn::Type::Path(p) => p
            .path
            .segments
            .iter()
            .map(|s| match &s.arguments {
                syn::PathArguments::AngleBracketed(a) => format!(
                    "{}<{}>",
                    s.ident,
                    a.args
                        .iter()
                        .map(|g| match g {
                            syn::GenericArgument::Type(t) => quote_type(t),
                            _ => String::new(),
                        })
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                _ => s.ident.to_string(),
            })
            .collect::<Vec<_>>()
            .join("::"),
        _ => String::new(),
    }
}
fn last(ty: &syn::Type) -> Option<&syn::PathSegment> {
    match ty {
        syn::Type::Path(ty) => ty.path.segments.last(),
        _ => None,
    }
}
#[test]
fn runtime_direction_is_the_owned_signal_not_a_plain_copy() {
    let file = read("runtime.rs");
    let ty = field(&file, "Runtime", "direction");
    let segment = last(ty).expect("direction source type");
    assert_eq!(
        segment.ident, "Signal",
        "runtime must own one canonical subscribable direction source"
    );
    let syn::PathArguments::AngleBracketed(args) = &segment.arguments else {
        panic!("Signal must name its value type");
    };
    assert!(args
        .args
        .iter()
        .any(|arg| matches!(arg, syn::GenericArgument::Type(ty)
        if last(ty).is_some_and(|segment| segment.ident == "LayoutDirection"))));
}
#[test]
fn mapping_direction_does_not_keep_a_second_writable_cell() {
    let file = read("mapping.rs");
    let ty = field(&file, "MappingRegistry", "direction");
    assert!(
        !last(ty).is_some_and(|segment| segment.ident == "Cell" || segment.ident == "Signal"),
        "Mapping must read the runtime source, not mirror-write another direction value"
    );
    assert!(file.items.iter().any(|item| matches!(item, syn::Item::Enum(item)
        if item.ident == "MappingDirection" && item.variants.iter().any(|variant|
            variant.fields.iter().any(|field| last(&field.ty).is_some_and(|segment| segment.ident == "ReadSignal"))))),
        "mounted Mapping direction must be a read-only source; bare arenas may retain a static variant");
    let binding = read("geometry_mount.rs");
    assert!(
        binding
            .items
            .iter()
            .any(|item| matches!(item, syn::Item::Struct(item) if item.ident == "GeometryBinding")),
        "geometry factories must preserve bounds, direction and owner together"
    );
}

#[test]
fn menu_visual_geometry_uses_mounted_owner_doors() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in [
        "menu_widget.rs",
        "menu_button.rs",
        "breadcrumb.rs",
        "command_palette.rs",
    ] {
        let text = fs::read_to_string(root.join(file)).unwrap();
        assert!(
            direction_policy_calls::failures(&text).is_empty(),
            "{file} still uses geometric reflection without its owner"
        );
    }
    let menu = fs::read_to_string(root.join("menu_widget.rs")).unwrap();
    let parsed = syn::parse_file(&menu).unwrap();
    // Card `w6-05b1` RE-POINT (not a weakening): the rows are the Menu's
    // items, painted by the Menu itself (the `MenuRow` arena child is
    // retired), so the binding the row paint reads is the Menu's own mounted
    // canonical one.
    let bounds = field(&parsed, "Menu", "layout_bounds");
    assert!(
        quote_type(bounds).contains("GeometryBounds"),
        "the menu that paints its rows needs its own canonical geometry binding"
    );
    assert!(squash(&menu).contains(&squash("GeometryMount::bounds(&self.layout_bounds)")));
    assert!(
        squash(&menu).contains(&squash("paint_row_content(&self.layout_bounds,")),
        "the rows paint through the menu's own binding"
    );
}

#[test]
fn collection_rectangle_paint_uses_owner_visual_projection() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in [
        "column_view.rs",
        "table_view.rs",
        "tree/widget.rs",
        "sheet_view.rs",
    ] {
        let text = fs::read_to_string(root.join(file)).unwrap();
        assert!(
            !text.contains(concat!("crate::mirror::", "rect(")),
            "{file} retains an ownerless rectangle reflection"
        );
        assert!(
            !text.contains(concat!("fn visual_", "rect(")),
            "{file} retains a second rectangle mapping door"
        );
        assert!(has_owner_projection(&text), "{file} must consume visual geometry through its owner or the explicit prepared-paint adapter");
    }
}

#[test]
fn dialog_avatar_dropdown_and_findbar_visuals_have_real_phase_owners() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for file in [
        "about_dialog.rs",
        "dialog.rs",
        "avatar.rs",
        "dropdown.rs",
        "find_bar.rs",
    ] {
        let text = fs::read_to_string(root.join("src").join(file)).unwrap();
        assert!(
            !text.contains(concat!("crate::mirror", "::")),
            "{file} still reflects without its phase owner"
        );
    }
    // The presenter contract lives in the crate's `__private` plumbing seam.
    let overlay = fs::read_to_string(root.join("../openapp-widget/src/__private.rs")).unwrap();
    let concrete = fs::read_to_string(root.join("src/find_bar.rs")).unwrap();
    assert!(actual_findbar_owns_geometry_and_children(&concrete), "the actual FindBar Widget must consume its own binding and register/expose both controller-owned fields");
    assert!(
        !overlay.contains(concat!("fn anchored_bar_", "rect(")),
        "pre-solve hook must not claim committed owner geometry"
    );
    assert!(overlay.contains(concat!("fn anchored_bar_", "region(")));
}

fn actual_findbar_owns_geometry_and_children(source: &str) -> bool {
    fn method<'a>(file: &'a syn::File, role: &str, name: &str) -> Option<&'a syn::ImplItemFn> {
        let mut found = Vec::new();
        for item in &file.items {
            if let syn::Item::Impl(item) = item {
                let owner = matches!(item.self_ty.as_ref(),syn::Type::Path(path) if path.path.segments.last().is_some_and(|s|s.ident=="FindBar"));
                let matching = item.trait_.as_ref().is_some_and(|(_, path, _)| {
                    path.segments.last().is_some_and(|s| s.ident == role)
                });
                if owner && matching {
                    found.extend(item.items.iter().filter_map(|item| match item {
                        syn::ImplItem::Fn(f) if f.sig.ident == name => Some(f),
                        _ => None,
                    }));
                }
            }
        }
        (found.len() == 1).then(|| found[0])
    }
    fn tail(method: &syn::ImplItemFn) -> Option<&syn::Expr> {
        match method.block.stmts.last()? {
            syn::Stmt::Expr(expr, _) => Some(expr),
            _ => None,
        }
    }
    fn inner(expr: &syn::Expr) -> &syn::Expr {
        match expr {
            syn::Expr::Call(call)
                if matches!(call.func.as_ref(),syn::Expr::Path(path) if path.path.is_ident("Some"))
                    && call.args.len() == 1 =>
            {
                inner(&call.args[0])
            }
            syn::Expr::MethodCall(call) if call.method == "unwrap_or_else" => inner(&call.receiver),
            _ => expr,
        }
    }
    fn is_self(expr: &syn::Expr) -> bool {
        matches!(expr,syn::Expr::Path(path) if path.path.is_ident("self"))
    }
    fn delegates(method: &syn::ImplItemFn, operation: &str) -> bool {
        tail(method).is_some_and(|expr|match inner(expr){
        syn::Expr::MethodCall(call)=>call.method==operation&&is_self(&call.receiver),
        syn::Expr::Call(call)=>matches!(call.func.as_ref(),syn::Expr::Path(path) if path.path.segments.iter().map(|s|s.ident.to_string()).collect::<Vec<_>>()==["FindBarOverlay",operation])&&call.args.first().is_some_and(is_self),
        _=>false,
    })
    }
    let Ok(file) = syn::parse_file(source) else {
        return false;
    };
    for (method_name, operation) in [
        ("geometry", "overlay_geometry"),
        ("register_children", "overlay_register_children"),
        ("children", "overlay_children"),
    ] {
        let Some(method) = method(&file, "Widget", method_name) else {
            return false;
        };
        if !delegates(method, operation) {
            return false;
        }
    }
    let Some(producer) = method(&file, "FindBarOverlay", "overlay_geometry").and_then(tail) else {
        return false;
    };
    matches!(inner(producer),syn::Expr::Call(call)
        if matches!(call.func.as_ref(),syn::Expr::Path(path) if path.path.segments.iter().map(|s|s.ident.to_string()).collect::<Vec<_>>()==["openapp_widget","GeometryMount","bounds"])
        && call.args.first().is_some_and(|arg|matches!(arg,syn::Expr::Reference(reference) if matches!(reference.expr.as_ref(),syn::Expr::Field(field) if is_self(&field.base)&&matches!(&field.member,syn::Member::Named(name) if name=="geometry_bounds")))))
}
#[test]
fn actual_findbar_owner_guard_rejects_missing_forwarding_and_discarded_binding() {
    let source = r#"impl Widget for FindBar {
        fn geometry(&self)->G {Some(FindBarOverlay::overlay_geometry(self).unwrap_or_else(fallback))}
        fn register_children(&mut self,arena:&mut A){self.overlay_register_children(arena);}
        fn children(&self,out:&mut V){self.overlay_children(out);}
    }
    impl FindBarOverlay for FindBar {fn overlay_geometry(&self)->G {Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))}}
    "#;
    assert!(actual_findbar_owns_geometry_and_children(source));
    for broken in [
        source.replace("self.overlay_children(out);", ""),
        source.replace("self.overlay_register_children(arena);", ""),
        source.replace(
            "Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))",
            "openapp_widget::GeometryMount::bounds(&self.geometry_bounds); None",
        ),
        source.replace("impl Widget for FindBar", "impl Widget for RetiredAdapter"),
    ] {
        assert!(!actual_findbar_owns_geometry_and_children(&broken));
    }
}

// Inspect actual calls, not comment/string mentions. The shared transient
// adapter must select its path from the actual owner's binding state.
fn has_owner_projection(source: &str) -> bool {
    let Ok(file) = syn::parse_file(source) else {
        return false;
    };
    struct Calls(bool);
    impl<'ast> syn::visit::Visit<'ast> for Calls {
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            self.0 |= call.method == "to_committed_visual_rect";
            syn::visit::visit_expr_method_call(self, call);
        }
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(path) = call.func.as_ref() {
                let route: Vec<_> = path
                    .path
                    .segments
                    .iter()
                    .map(|part| part.ident.to_string())
                    .collect();
                if route == ["crate", "prepared_paint", "place_committed"] && call.args.len() == 5 {
                    self.0 |= matches!(&call.args[2], syn::Expr::MethodCall(state)
                        if state.method == "is_bound" && state.args.is_empty());
                }
            }
            syn::visit::visit_expr_call(self, call);
        }
    }
    let mut calls = Calls(false);
    syn::visit::Visit::visit_file(&mut calls, &file);
    calls.0
}
#[test]
fn owner_projection_pin_rejects_unowned_or_comment_only_adapters() {
    let direct = "fn paint() { self.bounds.to_committed_visual_rect(rect); }";
    let adapter = "fn paint() { crate::prepared_paint::place_committed(ctx, &self.bounds, self.bounds.is_bound(), region, rect); }";
    assert!(has_owner_projection(direct));
    assert!(has_owner_projection(adapter));
    for bad in [
        adapter.replace("self.bounds.is_bound()", "false"),
        adapter.replace("prepared_paint", "unowned"),
        format!("// {adapter}"),
        "fn paint() {}".to_owned(),
    ] {
        assert!(!has_owner_projection(&bad));
    }
}

/// Whitespace-free, without a trailing comma before `)` / `}`: a needle reads
/// the same whatever rustfmt's layout.
fn squash(s: &str) -> String {
    s.split_whitespace()
        .collect::<String>()
        .replace(",)", ")")
        .replace(",}", "}")
}
