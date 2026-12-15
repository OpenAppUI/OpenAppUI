//! The local-point crossing must be both owned and consumed by Tooltip's pure projection.
use std::{fs, path::PathBuf};
use syn::visit::{self, Visit};
fn named_type(ty: &syn::Type, name: &str) -> bool {
    matches!(ty, syn::Type::Path(ty) if ty.path.segments.last().is_some_and(|part| part.ident == name))
}
fn point_space(ty: &syn::Type, marker: &str) -> bool {
    let syn::Type::Path(ty) = ty else {
        return false;
    };
    let Some(last) = ty.path.segments.last() else {
        return false;
    };
    let syn::PathArguments::AngleBracketed(args) = &last.arguments else {
        return false;
    };
    args.args.iter().any(|arg| match arg {
        syn::GenericArgument::Type(ty) if last.ident == "Point" => named_type(ty, marker),
        syn::GenericArgument::Type(ty) if last.ident == "Option" => point_space(ty, marker),
        _ => false,
    })
}
fn ident(expr: &syn::Expr, name: &str) -> bool {
    matches!(expr, syn::Expr::Path(path) if path.path.is_ident(name))
}
#[derive(Default)]
struct CrossingCalls {
    valid: bool,
    static_projection: bool,
}
impl<'ast> Visit<'ast> for CrossingCalls {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "window_to_local"
            && ident(&call.receiver, "geometry")
            && call.args.len() == 3
            && ident(&call.args[0], "frame")
            && matches!(&call.args[1], syn::Expr::Field(field) if ident(&field.base, "target")
                && matches!(&field.member, syn::Member::Named(name) if name == "window"))
        {
            self.valid = true;
        }
        if call.method == "with_frame"
            && call.args.len() == 1
            && ident(&call.args[0], "tooltip_placement")
        {
            self.static_projection = true;
        }
        visit::visit_expr_method_call(self, call);
    }
}
fn placement_uses_owned_crossing(function: &syn::ItemFn) -> bool {
    let inputs = function.sig.inputs.iter().collect::<Vec<_>>();
    let [syn::FnArg::Typed(input), syn::FnArg::Typed(frame)] = inputs.as_slice() else {
        return false;
    };
    let (syn::Pat::Tuple(names), syn::Type::Tuple(types)) = (input.pat.as_ref(), input.ty.as_ref())
    else {
        return false;
    };
    let owns_geometry = names.elems.iter().zip(&types.elems).any(|(name, ty)| {
        matches!(name, syn::Pat::Ident(name) if name.ident == "geometry")
            && named_type(ty, "GeometryBounds")
    });
    let borrowed_frame = matches!(frame.pat.as_ref(), syn::Pat::Ident(name) if name.ident == "frame")
        && matches!(frame.ty.as_ref(), syn::Type::Reference(reference) if named_type(&reference.elem, "Frame"));
    let mut calls = CrossingCalls::default();
    calls.visit_block(&function.block);
    owns_geometry && borrowed_frame && calls.valid
}
#[test]
fn window_to_local_is_a_geometry_handle_crossing_with_a_real_tooltip_consumer() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let geometry = syn::parse_file(
        &fs::read_to_string(crates.join("openapp-widget/src/geometry.rs")).unwrap(),
    )
    .unwrap();
    let methods: Vec<_> = geometry.items.iter().filter_map(|item| match item {
        syn::Item::Impl(item) if matches!(item.self_ty.as_ref(), syn::Type::Path(ty) if ty.path.is_ident("GeometryBounds")) => Some(item), _ => None,
    }).flat_map(|item| &item.items).filter_map(|item| match item { syn::ImplItem::Fn(method) => Some(method), _ => None }).collect();
    let door = methods
        .iter()
        .find(|method| method.sig.ident == "window_to_local")
        .expect("local geometry must be reached through the bound handle, not an unowned frame");
    assert!(matches!(door.vis, syn::Visibility::Public(_)));
    assert!(
        door.sig
            .inputs
            .iter()
            .any(|arg| matches!(arg, syn::FnArg::Typed(arg) if point_space(&arg.ty, "Window"))),
        "the crossing must take a typed window point"
    );
    assert!(
        matches!(&door.sig.output, syn::ReturnType::Type(_, ty) if point_space(ty, "Local")),
        "the crossing must return a typed local point"
    );
    assert!(
        !methods.iter().any(|method| method.sig.ident == "owner"
            && matches!(method.vis, syn::Visibility::Public(_))),
        "do not expose an unused identity accessor instead of validating the crossing"
    );
    let tooltip = syn::parse_file(
        &fs::read_to_string(crates.join("openapp-widgets/src/tooltip.rs")).unwrap(),
    )
    .unwrap();
    let owner = tooltip
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Impl(item)
                if item.trait_.is_some()
                    && matches!(item.self_ty.as_ref(), syn::Type::Path(ty)
            if ty.path.is_ident("TooltipOverlay"))
                    && item.items.iter().any(|item| {
                        matches!(item, syn::ImplItem::Fn(method)
            if method.sig.ident == "mapping")
                    }) =>
            {
                Some(item)
            }
            _ => None,
        })
        .expect("TooltipOverlay's real widget implementation");
    assert!(owner
        .items
        .iter()
        .any(|item| matches!(item, syn::ImplItem::Fn(method) if method.sig.ident == "geometry")));
    let mapping = owner
        .items
        .iter()
        .find_map(|item| match item {
            syn::ImplItem::Fn(method) if method.sig.ident == "mapping" => Some(method),
            _ => None,
        })
        .unwrap();
    let mut calls = CrossingCalls::default();
    calls.visit_block(&mapping.block);
    assert!(
        calls.static_projection,
        "Mapping keeps its noncapturing function-pointer projection"
    );
    let placement = tooltip
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Fn(function) if function.sig.ident == "tooltip_placement" => Some(function),
            _ => None,
        })
        .expect("the consumed placement function");
    assert!(placement_uses_owned_crossing(placement), "placement must receive a GeometryBounds handle in its owned tuple and call that receiver with frame and target.window");
}
#[test]
fn crossing_reader_control_rejects_wrong_receiver_type_or_window_argument() {
    let actual = "fn tooltip_placement((target, bubble, gap, geometry): (T, T, T, GeometryBounds), frame: &Frame<'_>) { geometry.window_to_local(frame, target.window, point); }";
    assert!(placement_uses_owned_crossing(
        &syn::parse_str(actual).unwrap()
    ));
    for wrong in [
        actual.replace("GeometryBounds", "Unrelated"),
        actual.replace("geometry.window_to_local", "frame.window_to_local"),
        actual.replace("target.window", "other.window"),
        actual.replace(
            "geometry.window_to_local(frame, target.window, point);",
            "let text = \"geometry.window_to_local(frame, target.window, point)\";",
        ),
    ] {
        assert!(!placement_uses_owned_crossing(
            &syn::parse_str(&wrong).unwrap()
        ));
    }
}
