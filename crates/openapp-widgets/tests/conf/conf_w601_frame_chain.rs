//! Stage-a current-source/current-API REDs. No proposed API is needed to compile.
use std::{
    fs,
    path::{Path, PathBuf},
};
use syn::{
    visit::{self, Visit},
    GenericArgument, PathArguments, Type,
};
fn widget_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src")
}
fn source(path: &Path) -> syn::File {
    syn::parse_file(&fs::read_to_string(path).unwrap()).unwrap()
}
fn space(ty: &Type, carrier: &str, marker: &str) -> bool {
    let Type::Path(ty) = ty else {
        return false;
    };
    let Some(last) = ty.path.segments.last() else {
        return false;
    };
    let PathArguments::AngleBracketed(args) = &last.arguments else {
        return false;
    };
    last.ident == carrier && args.args.iter().any(|arg| matches!(arg,
        GenericArgument::Type(Type::Path(ty)) if ty.path.segments.last().is_some_and(|last| last.ident == marker)))
}
#[test]
fn committed_to_local_door_expresses_both_spaces_in_its_real_signature() {
    let file = source(&widget_src().join("geometry.rs"));
    let method = file
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Impl(item)
                if matches!(item.self_ty.as_ref(), Type::Path(ty)
            if ty.path.segments.last().is_some_and(|last| last.ident == "GeometryBounds")) =>
            {
                Some(item)
            }
            _ => None,
        })
        .flat_map(|item| &item.items)
        .find_map(|item| match item {
            syn::ImplItem::Fn(method) if method.sig.ident == "to_local" => Some(method),
            _ => None,
        })
        .expect("the geometry handle owns the event-localization door");
    assert!(
        method
            .sig
            .inputs
            .iter()
            .any(|arg| matches!(arg, syn::FnArg::Typed(arg)
        if space(&arg.ty, "Point", "Committed"))),
        "dispatch already inverted the window mapping: the input must say Committed"
    );
    assert!(
        matches!(&method.sig.output, syn::ReturnType::Type(_, ty) if space(ty, "Point", "Local")),
        "a localized point must remain visibly Local to its next consumer"
    );
}
// The surviving names are policy choices, never geometry/paint transports.
fn direction_policy_name(name: &str) -> bool {
    matches!(
        name,
        "start_is_left" | "align" | "text_align" | "start_offset"
    )
}
fn policy_type(ty: &Type) -> Option<String> {
    let Type::Path(ty) = ty else {
        return None;
    };
    if ty.qself.is_some()
        || ty
            .path
            .segments
            .iter()
            .any(|s| !matches!(s.arguments, PathArguments::None))
    {
        return None;
    }
    let path = ty
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect::<Vec<_>>()
        .join("::");
    match path.as_str() {
        "bool" | "f32" | "Alignment" | "LayoutDirection" => Some(path),
        "openapp_style::TextAlign" => Some("TextAlign".into()),
        _ => None,
    }
}
// The variant matches behind `align` / `text_align` live at the enums' homes
// (policy P1: a growable enum is matched only in its defining crate), so a
// policy body may also call `Alignment::mirrored_horizontally` and pick from
// openapp-style's per-variant `TextAlignTable`, whose entries are `TextAlign`
// paths. Nothing else is admitted: no geometry carrier enters that way.
const HOME_TEXT_ALIGN_TABLE: [&str; 3] = ["openapp_style", "__private", "TextAlignTable"];
#[derive(Default)]
struct PolicyBody {
    errors: Vec<String>,
}
impl<'ast> Visit<'ast> for PolicyBody {
    fn visit_type(&mut self, ty: &'ast Type) {
        if policy_type(ty).is_none() {
            self.errors.push("non-policy body type".into());
        }
        visit::visit_type(self, ty);
    }
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        let allowed = matches!(call.func.as_ref(), syn::Expr::Path(path)
            if path.qself.is_none() && path.path.segments.len() == 1
            && path.path.segments[0].ident == "start_is_left");
        if !allowed {
            self.errors.push("non-policy body call".into());
        }
        visit::visit_expr_call(self, call);
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let home_call = call.method == "mirrored_horizontally" && call.args.is_empty()
            || call.method == "pick" && call.args.len() == 1;
        if !(call.method == "is_rtl" && call.args.is_empty() || home_call)
            || call.turbofish.is_some()
        {
            self.errors.push("non-policy method call".into());
        }
        visit::visit_expr_method_call(self, call);
    }
    fn visit_path(&mut self, path: &'ast syn::Path) {
        let names = path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>();
        let allowed = names.len() == 1
            && !matches!(
                names[0].as_str(),
                "Point" | "Rect" | "Painter" | "Image" | "Frame"
            )
            || names.len() == 2 && names[0] == "Alignment"
            || names.len() == 3 && names[0] == "openapp_style" && names[1] == "TextAlign"
            || names == HOME_TEXT_ALIGN_TABLE;
        if !allowed {
            self.errors.push("non-policy path/carrier".into());
        }
        visit::visit_path(self, path);
    }
    fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
        let names = node
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>();
        if names != HOME_TEXT_ALIGN_TABLE || node.rest.is_some() {
            self.errors.push("structure construction in policy".into());
        }
        visit::visit_expr_struct(self, node);
    }
    fn visit_expr_field(&mut self, node: &'ast syn::ExprField) {
        self.errors.push("carrier field access in policy".into());
        visit::visit_expr_field(self, node);
    }
    fn visit_item(&mut self, _node: &'ast syn::Item) {
        self.errors.push("nested item in policy".into());
    }
    fn visit_macro(&mut self, _node: &'ast syn::Macro) {
        self.errors.push("opaque macro in policy".into());
    }
}
fn direction_policy_failures(file: &syn::File) -> Vec<String> {
    let mut failures = Vec::new();
    let mut found = std::collections::BTreeSet::new();
    for item in &file.items {
        match item {
            syn::Item::Use(item) => {
                // Exactly the two unaliased enum imports; aliases cannot hide carriers.
                let valid = match &item.tree {
                    syn::UseTree::Path(path) if path.ident == "openapp_geo" => match path.tree.as_ref() {
                        syn::UseTree::Group(group) => group.items.len() == 2 && group.items.iter().all(|tree|
                            matches!(tree, syn::UseTree::Name(name) if name.ident == "Alignment" || name.ident == "LayoutDirection")),
                        _ => false,
                    },
                    _ => false,
                };
                if !valid {
                    failures.push("non-policy import".into());
                }
            }
            syn::Item::Fn(item) => {
                let name = item.sig.ident.to_string();
                let expected: (&[&str], &str) = match name.as_str() {
                    "start_is_left" => (&["LayoutDirection"], "bool"),
                    "align" => (&["LayoutDirection", "Alignment"], "Alignment"),
                    "text_align" => (
                        &["LayoutDirection", "TextAlign", "bool", "bool"],
                        "TextAlign",
                    ),
                    "start_offset" => (&["LayoutDirection", "f32"], "f32"),
                    _ => {
                        failures.push(format!("unexpected policy declaration {name}"));
                        continue;
                    }
                };
                if !found.insert(name.clone()) {
                    failures.push(format!("duplicate policy {name}"));
                }
                let args: Option<Vec<_>> = item
                    .sig
                    .inputs
                    .iter()
                    .map(|arg| match arg {
                        syn::FnArg::Typed(arg) => policy_type(&arg.ty),
                        _ => None,
                    })
                    .collect();
                let output = match &item.sig.output {
                    syn::ReturnType::Type(_, ty) => policy_type(ty),
                    _ => None,
                };
                if args
                    .as_ref()
                    .map(|xs| xs.iter().map(String::as_str).collect::<Vec<_>>())
                    != Some(expected.0.to_vec())
                    || output.as_deref() != Some(expected.1)
                    || !item.sig.generics.params.is_empty()
                    || item.sig.generics.where_clause.is_some()
                    || item.sig.unsafety.is_some()
                    || item.sig.asyncness.is_some()
                    || item.sig.abi.is_some()
                    || item.sig.variadic.is_some()
                {
                    failures.push(format!("non-policy signature {name}"));
                }
                let mut body = PolicyBody::default();
                body.visit_block(&item.block);
                failures.extend(
                    body.errors
                        .into_iter()
                        .map(|error| format!("{name}: {error}")),
                );
            }
            _ => {
                failures.push("non-function policy item (aliases/storage/macros forbidden)".into())
            }
        }
    }
    if found.len() != 4 {
        failures.push("all four direction-policy definitions required".into());
    }
    failures
}

// This dispatcher is a Visual -> Committed owner lift, not the retired same-space mirror.
fn typed_visual_owner_lift(function: &syn::ItemFn) -> bool {
    fn named_ref(ty: &Type, name: &str) -> bool {
        matches!(ty, Type::Reference(r) if matches!(r.elem.as_ref(), Type::Path(p)
            if p.path.segments.last().is_some_and(|s|s.ident==name)))
    }
    let args: Vec<_> = function
        .sig
        .inputs
        .iter()
        .filter_map(|arg| match arg {
            syn::FnArg::Typed(arg) => Some(arg.ty.as_ref()),
            _ => None,
        })
        .collect();
    if args.len() != 4
        || !function.sig.generics.params.is_empty()
        || !named_ref(args[0], "PaintCtx")
        || !named_ref(args[1], "GeometryBounds")
        || !matches!(args[2],Type::Path(p) if p.path.is_ident("bool"))
        || !space(args[3], "Rect", "Visual")
        || !matches!(&function.sig.output,syn::ReturnType::Type(_,ty) if space(ty,"Rect","Committed"))
    {
        return false;
    }
    fn path(expr: &syn::Expr, name: &str) -> bool {
        matches!(expr,syn::Expr::Path(p) if p.path.is_ident(name))
    }
    fn only_expr(block: &syn::Block) -> Option<&syn::Expr> {
        match block.stmts.as_slice() {
            [syn::Stmt::Expr(expr, None)] => Some(expr),
            _ => None,
        }
    }
    fn lift(expr: &syn::Expr) -> Option<&syn::Expr> {
        match expr {
            syn::Expr::MethodCall(c)
                if c.method == "to_committed_visual_rect"
                    && c.turbofish.is_none()
                    && c.args.len() == 1
                    && path(&c.args[0], "rect") =>
            {
                Some(&c.receiver)
            }
            _ => None,
        }
    }
    let names = ["ctx", "bounds", "is_reactive", "rect"];
    if !function.sig.inputs.iter().zip(names).all(|(arg, name)| {
        matches!(arg,
        syn::FnArg::Typed(arg) if matches!(arg.pat.as_ref(),syn::Pat::Ident(i) if i.ident==name))
    }) {
        return false;
    }
    let Some(syn::Expr::If(branch)) = only_expr(&function.block) else {
        return false;
    };
    if !path(&branch.cond, "is_reactive") {
        return false;
    }
    if !only_expr(&branch.then_branch)
        .and_then(lift)
        .is_some_and(|e| path(e, "bounds"))
    {
        return false;
    }
    let Some((_, other)) = &branch.else_branch else {
        return false;
    };
    let syn::Expr::Block(other) = other.as_ref() else {
        return false;
    };
    let Some(syn::Expr::MethodCall(expect)) = only_expr(&other.block).and_then(lift) else {
        return false;
    };
    if expect.method != "expect"
        || expect.args.len() != 1
        || !path(&expect.args[0], "UNPREPARED_GEOMETRY_MSG")
    {
        return false;
    }
    matches!(expect.receiver.as_ref(),syn::Expr::MethodCall(frame) if frame.method=="detached_frame"
        && frame.args.is_empty() && frame.turbofish.is_none() && path(&frame.receiver,"ctx"))
}

#[derive(Default)]
struct RetiredGeometry {
    hits: Vec<String>,
}
impl<'ast> Visit<'ast> for RetiredGeometry {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = call.func.as_ref() {
            if path.path.segments.iter().any(|part| part.ident == "mirror")
                && !path
                    .path
                    .segments
                    .last()
                    .is_some_and(|part| direction_policy_name(&part.ident.to_string()))
            {
                self.hits.push("retired mirror geometry call".into());
            }
        }
        visit::visit_expr_call(self, call);
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "visual_x" || call.method == "visual_rect" {
            self.hits.push(call.method.to_string());
        }
        visit::visit_expr_method_call(self, call);
    }
    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        if function.sig.ident == "visual_x"
            || (function.sig.ident == "visual_rect" && !typed_visual_owner_lift(function))
        {
            self.hits
                .push(format!("{} declaration", function.sig.ident));
        }
        visit::visit_item_fn(self, function);
    }
    fn visit_impl_item_fn(&mut self, method: &'ast syn::ImplItemFn) {
        if method.sig.ident == "interaction_bounds" {
            self.hits.push("interaction_bounds declaration".into());
        }
        if method.sig.ident == "visual_x" || method.sig.ident == "visual_rect" {
            self.hits.push(format!("{} declaration", method.sig.ident));
        }
        visit::visit_impl_item_fn(self, method);
    }
}
fn scan_dir(dir: &Path, failures: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            scan_dir(&path, failures);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let mut census = RetiredGeometry::default();
            census.visit_file(&source(&path));
            failures.extend(
                census
                    .hits
                    .into_iter()
                    .map(|hit| format!("{}: {hit}", path.display())),
            );
        }
    }
}
#[test]
fn widget_geometry_has_no_retired_mirror_or_private_local_rect_door() {
    let mut failures = Vec::new();
    scan_dir(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut failures,
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
#[test]
fn retired_shape_visitor_reads_code_not_comments_or_literals() {
    for (code, count) in [
        ("fn f() { crate::mirror::x(d, r, x, 0.0); b.visual_rect(r); }", 2),
        ("impl A { fn interaction_bounds(&self) {} }", 1),
        ("fn f() { let s = \"mirror::x visual_rect interaction_bounds\"; /* mirror::x */ b.visual(r); }", 0),
    ] {
        let mut census = RetiredGeometry::default(); census.visit_file(&syn::parse_file(code).unwrap());
        assert_eq!(census.hits.len(), count);
    }
}

#[test]
fn all_geometry_producers_retire_same_space_reflection_apis_and_module() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_owned();
    let mut failures = Vec::new();
    for name in [
        "openapp-geo",
        "openapp-widget",
        "openapp-widgets",
        "openapp-devtools",
    ] {
        scan_dir(&crates.join(name).join("src"), &mut failures);
    }
    // The mirror module keeps four scalar/alignment choices; its shape is
    // checked, not filename-exempted.
    let policy = source(&crates.join("openapp-widgets/src/mirror.rs"));
    failures.extend(direction_policy_failures(&policy));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
#[test]
fn retirement_census_rejects_unused_legacy_declarations() {
    let mut census = RetiredGeometry::default();
    census.visit_file(&syn::parse_file("impl D { fn visual_x<S>(&self, r: Rect<S>) {} fn visual_rect<S>(&self, r: Rect<S>) {} } fn visual_x(r: Rect) {} fn visual_rect(r: Rect) {}").unwrap());
    assert_eq!(
        census.hits.len(),
        4,
        "unused free and generic doors must not survive simply because all callers migrated"
    );
}

#[test]
fn direction_policy_allows_choices_but_rejects_unused_or_renamed_geometry_doors() {
    let valid = include_str!("../../src/mirror.rs");
    assert!(direction_policy_failures(&syn::parse_file(valid).unwrap()).is_empty());
    for extra in [
        "fn x(d: LayoutDirection, r: Rect) -> Rect { r }",
        "fn new_geometry_name(r: Point<Local>) -> Point<Committed> { todo!() }",
        "type Alignment = Rect;",
        "use openapp_geo::Rect as Hidden;",
    ] {
        assert!(
            !direction_policy_failures(&syn::parse_file(&format!("{valid}\n{extra}")).unwrap())
                .is_empty(),
            "unused door accepted: {extra}"
        );
    }
}
#[test]
fn direction_policy_rejects_carriers_hidden_inside_an_allowed_named_body() {
    let valid = include_str!("../../src/mirror.rs");
    let old = "!direction.is_rtl()";
    assert!(
        valid.contains(old),
        "control mutation must replace the real expression"
    );
    for bad in [
        "{ let rect = openapp_geo::Rect::new(0.0, 0.0, 1.0, 1.0); rect.size.width > 0.0 }",
        "{ let point: Point<Local>; true }",
        "{ fn secret(p: Rect) -> Rect { p } true }",
        "{ geometry_door!(); true }",
        "{ let carrier = Carrier { width: 1.0 }; carrier.pick(true) }",
    ] {
        let file = syn::parse_file(&valid.replacen(old, bad, 1)).unwrap();
        assert!(
            !direction_policy_failures(&file).is_empty(),
            "body carrier accepted: {bad}"
        );
    }
    let comments = valid.replacen(
        old,
        "{ let text = \"Rect Point Painter\"; /* Rect::new */ !direction.is_rtl() }",
        1,
    );
    assert!(direction_policy_failures(&syn::parse_file(&comments).unwrap()).is_empty());
}

#[test]
fn transient_text_uses_only_a_borrowed_owner_frame_and_the_shared_lift() {
    let text = include_str!("../../src/text.rs");
    let paint = include_str!("../../../openapp-widget/src/paint.rs");
    let local = include_str!("../../../openapp-widget/src/local_paint.rs");
    let mounted = include_str!("../../../openapp-widget/src/geometry.rs");
    assert!(squash(local).contains(&squash("pub struct DetachedPaintFrame<'scope>")));
    assert!(squash(local).contains(&squash("state: &'scope DetachedPaintState")));
    assert!(squash(local).contains(&squash("self.authority.assert_current(&self.state.owner)")));
    assert!(squash(paint).contains(&squash("self.detached_paint_frame = previous_frame;")));
    assert!(squash(text).contains(&squash(
        "let paint_origin = if self.prepared_ink.is_reactive()"
    )));
    assert!(squash(text).contains(&squash("ctx.detached_frame().expect(")));
    assert!(squash(local).contains(&squash(
        "crate::frame::local_to_committed(point, self.state.bounds.origin)"
    )));
    assert!(squash(mounted).contains(&squash(
        "crate::frame::local_to_committed(pos, bounds.origin)"
    )));
}

#[test]
fn typed_owner_lift_does_not_exempt_same_space_or_arbitrary_geometry() {
    let file = syn::parse_file(include_str!("../../src/prepared_paint.rs")).unwrap();
    let actual = file
        .items
        .iter()
        .find_map(|i| match i {
            syn::Item::Fn(f) if f.sig.ident == "visual_rect" => Some(f),
            _ => None,
        })
        .unwrap();
    assert!(
        typed_visual_owner_lift(actual),
        "actual dispatcher must preserve the owner-bound typed lift"
    );
    let mut wrong = actual.clone();
    let syn::FnArg::Typed(arg) = wrong.sig.inputs.last_mut().unwrap() else {
        panic!()
    };
    *arg.ty = syn::parse_str("Rect<Committed>").unwrap();
    assert!(
        !typed_visual_owner_lift(&wrong),
        "same-space geometry must remain rejected"
    );
    let mut wrong = actual.clone();
    *wrong.block = syn::parse_str("{ rect }").unwrap();
    assert!(
        !typed_visual_owner_lift(&wrong),
        "signature alone is not authority"
    );
    let mut wrong = actual.clone();
    *wrong.block = syn::parse_str("{ Rect::new(rect.origin.x,0.0,1.0,1.0) }").unwrap();
    assert!(
        !typed_visual_owner_lift(&wrong),
        "numeric retagging cannot imitate an owner lift"
    );
}

/// Whitespace-free, without a trailing comma before `)` / `}`: a needle reads
/// the same whatever rustfmt's layout.
fn squash(s: &str) -> String {
    s.split_whitespace()
        .collect::<String>()
        .replace(",)", ")")
        .replace(",}", "}")
}
