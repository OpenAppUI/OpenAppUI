//! Outside-only common AX owner original; no future API imports.
use syn::{GenericArgument, Item, PathArguments, TraitItem, Type};
fn unconditional(attrs: &[syn::Attribute]) -> bool {
    !attrs
        .iter()
        .any(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"))
}
fn named(ty: &Type, name: &str) -> bool {
    matches!(ty,Type::Path(path) if path.qself.is_none() && path.path.segments.last()
        .is_some_and(|last|last.ident==name && matches!(last.arguments,PathArguments::None)))
}
fn arguments<'a>(ty: &'a Type, owner: &str) -> Option<Vec<&'a Type>> {
    let Type::Path(path) = ty else { return None };
    let last = path.path.segments.last()?;
    if path.qself.is_some() || last.ident != owner {
        return None;
    }
    let PathArguments::AngleBracketed(args) = &last.arguments else {
        return None;
    };
    args.args
        .iter()
        .map(|arg| match arg {
            GenericArgument::Type(ty) => Some(ty),
            _ => None,
        })
        .collect()
}
fn owner(root: &str, widget: &str) -> bool {
    let root = syn::parse_file(root).expect("actual publisher syntax");
    let widget = syn::parse_file(widget).expect("actual widget trait syntax");
    let native_map = root
        .items
        .iter()
        .find_map(|item| match item {
            Item::Struct(item) if item.ident == "WindowAxState" && unconditional(&item.attrs) => {
                item.fields
                    .iter()
                    .find(|field| {
                        field
                            .ident
                            .as_ref()
                            .is_some_and(|name| name == "ax_text_run_owner")
                            && unconditional(&field.attrs)
                    })
                    .map(|field| &field.ty)
            }
            _ => None,
        })
        .is_some_and(|ty| {
            let Some(args) = arguments(ty, "HashMap") else {
                return false;
            };
            if args.len() != 2 || !named(args[0], "NodeId") {
                return false;
            }
            let Type::Tuple(pair) = args[1] else {
                return false;
            };
            pair.elems.len() == 2
                && named(&pair.elems[0], "AxTextOwner")
                && named(&pair.elems[1], "usize")
        });
    let hook = widget
        .items
        .iter()
        .find_map(|item| match item {
            Item::Trait(item) if item.ident == "Widget" && unconditional(&item.attrs) => {
                item.items.iter().find_map(|item| match item {
                    TraitItem::Fn(method)
                        if method.sig.ident == "accessibility_text_surfaces"
                            && unconditional(&method.attrs) =>
                    {
                        let syn::ReturnType::Type(_, ty) = &method.sig.output else {
                            return None;
                        };
                        Some(ty)
                    }
                    _ => None,
                })
            }
            _ => None,
        })
        .is_some_and(|ty| {
            arguments(ty, "Option")
                .is_some_and(|args| args.len() == 1 && named(args[0], "AxTextSurfaces"))
        });
    native_map && hook
}
#[test]
fn one_native_widget_text_owner_map_distinguishes_primary_and_keyed_editable_sources() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let publisher = std::fs::read_to_string(root.join("accessibility_publish.rs")).unwrap();
    let widget = std::fs::read_to_string(root.join("widget.rs")).unwrap();
    assert!(owner(&publisher,&widget),"F1b: actual WindowAxState text-run owner and actual Widget hook must carry primary/keyed editable sources; WidgetId-only endpoints cannot isolate body and regional text");
}
#[test]
fn common_ax_owner_detector_rejects_conditional_disconnected_and_literal_standins() {
    let root = "struct WindowAxState { ax_text_run_owner: HashMap<NodeId,(AxTextOwner,usize)> }";
    let widget =
        "trait Widget { fn accessibility_text_surfaces(&self)->Option<AxTextSurfaces> {None} }";
    assert!(owner(root, widget));
    for fake in [
        "struct Other { ax_text_run_owner: HashMap<NodeId,(AxTextOwner,usize)> }",
        "#[cfg(test)] struct WindowAxState { ax_text_run_owner: HashMap<NodeId,(AxTextOwner,usize)> }",
        "struct WindowAxState { #[cfg(test)] ax_text_run_owner: HashMap<NodeId,(AxTextOwner,usize)> }",
        "struct WindowAxState { ax_text_run_owner: HashMap<NodeId,(WidgetId,usize)> }",
        "struct WindowAxState { ax_text_run_owner: HashMap<NodeId,(AxTextOwner,u64)> }",
        "const DECOY:&str=\"struct WindowAxState { ax_text_run_owner: HashMap<NodeId,(AxTextOwner,usize)> }\";",
        "fn helper(){struct WindowAxState { ax_text_run_owner: HashMap<NodeId,(AxTextOwner,usize)> }}",
    ] {assert!(!owner(fake,widget),"publisher standin: {fake}");}
    for fake in [
        "trait Other { fn accessibility_text_surfaces(&self)->Option<AxTextSurfaces> {None} }",
        "#[cfg(test)] trait Widget { fn accessibility_text_surfaces(&self)->Option<AxTextSurfaces> {None} }",
        "trait Widget { #[cfg(test)] fn accessibility_text_surfaces(&self)->Option<AxTextSurfaces> {None} }",
        "trait Widget { fn accessibility_text_surfaces(&self)->Option<AxTextContent> {None} }",
        "trait Widget { fn accessibility_text_surfaces(&self)->Vec<AxTextSurfaces> {vec![]} }",
        "const DECOY:&str=\"trait Widget { fn accessibility_text_surfaces(&self)->Option<AxTextSurfaces> {None} }\";",
    ] {assert!(!owner(root,fake),"trait standin: {fake}");}
}
