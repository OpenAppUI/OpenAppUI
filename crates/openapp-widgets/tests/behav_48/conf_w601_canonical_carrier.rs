//! One canonical storage type, with the original diagnostic spelling.
use std::{fs, path::PathBuf};
#[test]
fn window_root_point_and_rect_are_aliases_of_the_generic_carriers() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-geo/src");
    let lib = syn::parse_file(&fs::read_to_string(root.join("lib.rs")).unwrap()).unwrap();
    for name in ["Point", "Rect"] {
        let alias = lib
            .items
            .iter()
            .find_map(|item| match item {
                syn::Item::Type(item) if item.ident == name => Some(item),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{name} still has a separate untyped implementation"));
        let syn::Type::Path(path) = alias.ty.as_ref() else {
            panic!("{name} must name its real typed carrier");
        };
        let last = path.path.segments.last().unwrap();
        assert_eq!(last.ident, name);
        let syn::PathArguments::AngleBracketed(args) = &last.arguments else {
            panic!("missing Window marker");
        };
        assert!(args.args.iter().any(
            |arg| matches!(arg, syn::GenericArgument::Type(syn::Type::Path(path))
            if path.path.segments.last().is_some_and(|last| last.ident == "Window"))
        ));
    }
}
#[test]
fn typed_carriers_preserve_the_existing_point_and_rect_debug_format() {
    use openapp_geo::space::{Local, Point, Rect};
    assert_eq!(
        format!("{:?}", Point::<Local>::new(1.0, -0.0)),
        "Point { x: 1.0, y: -0.0 }"
    );
    assert_eq!(
        format!("{:?}", Rect::<Local>::new(1.0, 2.0, 3.0, 4.0)),
        "Rect { origin: Point { x: 1.0, y: 2.0 }, size: Size { width: 3.0, height: 4.0 } }"
    );
}
