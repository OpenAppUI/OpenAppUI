//! The real event carrier and handler door must carry their coordinate markers.
use std::{fs, path::PathBuf};
fn carries(ty: &syn::Type, carrier: &str, marker: &str) -> bool {
    if let syn::Type::Reference(reference) = ty {
        return carries(&reference.elem, carrier, marker);
    }
    let syn::Type::Path(ty) = ty else {
        return false;
    };
    let Some(last) = ty.path.segments.last() else {
        return false;
    };
    let syn::PathArguments::AngleBracketed(args) = &last.arguments else {
        return false;
    };
    last.ident == carrier
        && args.args.iter().any(|arg| {
            matches!(arg, syn::GenericArgument::Type(syn::Type::Path(path))
        if path.path.segments.last().is_some_and(|last| last.ident == marker))
        })
}
#[test]
fn all_eleven_event_positions_use_the_actual_event_space_parameter() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let platform =
        syn::parse_file(&fs::read_to_string(crates.join("openapp-platform/src/event.rs")).unwrap())
            .unwrap();
    let event = platform
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Enum(item) if item.ident == "UiEvent" => Some(item),
            _ => None,
        })
        .unwrap();
    assert!(
        event
            .generics
            .type_params()
            .any(|parameter| parameter.ident == "S"),
        "UiEvent has no coordinate-space parameter"
    );
    let expected = [
        "MouseDown",
        "MouseUp",
        "MouseMove",
        "Scroll",
        "Magnify",
        "Rotate",
        "FileHovered",
        "FileDrop",
        "InternalDragStarted",
        "InternalDragOver",
        "InternalDrop",
    ];
    for name in expected {
        let variant = event
            .variants
            .iter()
            .find(|variant| variant.ident == name)
            .unwrap();
        let position = variant
            .fields
            .iter()
            .find(|field| field.ident.as_ref().is_some_and(|name| name == "pos"))
            .unwrap();
        assert!(
            carries(&position.ty, "Point", "S"),
            "{name}.pos must use the event's actual marker"
        );
    }
}
#[test]
fn widget_delivery_and_owned_localization_are_distinct_real_signatures() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src");
    let widget = syn::parse_file(&fs::read_to_string(root.join("widget.rs")).unwrap()).unwrap();
    let contract = widget
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Trait(item) if item.ident == "Widget" => Some(item),
            _ => None,
        })
        .unwrap();
    let handle = contract
        .items
        .iter()
        .find_map(|item| match item {
            syn::TraitItem::Fn(method) if method.sig.ident == "handle" => Some(method),
            _ => None,
        })
        .unwrap();
    assert!(handle.sig.inputs.iter().any(
        |arg| matches!(arg, syn::FnArg::Typed(arg) if carries(&arg.ty, "UiEvent", "Committed"))
    ));
    let geometry = syn::parse_file(&fs::read_to_string(root.join("geometry.rs")).unwrap()).unwrap();
    let localize = geometry.items.iter().filter_map(|item| match item {
        syn::Item::Impl(item) if matches!(item.self_ty.as_ref(), syn::Type::Path(path) if path.path.is_ident("GeometryBounds")) => Some(item), _ => None,
    }).flat_map(|item| &item.items).find_map(|item| match item {
        syn::ImplItem::Fn(method) if method.sig.ident == "localize" => Some(method), _ => None,
    }).unwrap();
    assert!(localize.sig.inputs.iter().any(
        |arg| matches!(arg, syn::FnArg::Typed(arg) if carries(&arg.ty, "UiEvent", "Committed"))
    ));
    assert!(
        matches!(&localize.sig.output, syn::ReturnType::Type(_, ty) if carries(ty, "UiEvent", "Local")),
        "localization must own the differently typed event"
    );
}
