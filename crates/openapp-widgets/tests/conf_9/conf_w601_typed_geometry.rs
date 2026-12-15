//! The consumed w6-01 foundation must carry spaces in types, not comments.
use std::{fs, path::PathBuf};

#[test]
fn typed_point_and_rect_have_distinct_space_parameters_without_retagging() {
    let geo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-geo/src");
    let path = geo.join("space.rs");
    assert!(
        path.is_file(),
        "w6-01: the shared typed coordinate vocabulary is absent"
    );
    let parsed = syn::parse_file(&fs::read_to_string(&path).unwrap()).unwrap();
    let lib = syn::parse_file(&fs::read_to_string(geo.join("lib.rs")).unwrap()).unwrap();
    assert!(
        lib.items
            .iter()
            .any(|item| matches!(item, syn::Item::Mod(module)
        if module.ident == "space" && matches!(module.vis, syn::Visibility::Public(_)))),
        "the real shared vocabulary must be publicly connected to the geometry crate"
    );
    for name in ["Point", "Rect"] {
        let declaration = parsed
            .items
            .iter()
            .find_map(|item| match item {
                syn::Item::Struct(item) if item.ident == name => Some(item),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing actual typed {name} declaration"));
        assert!(matches!(declaration.vis, syn::Visibility::Public(_)));
        assert!(
            declaration
                .generics
                .type_params()
                .any(|parameter| parameter.ident == "S"),
            "{name} must carry its space through its actual type"
        );
    }
    for item in &parsed.items {
        if let syn::Item::Impl(item) = item {
            if let Some((_, path, _)) = &item.trait_ {
                assert!(
                    !path
                        .segments
                        .last()
                        .is_some_and(|segment| segment.ident == "From" || segment.ident == "Into"),
                    "space changes belong to the owner-bound Frame, never a blanket conversion"
                );
            }
            for method in &item.items {
                if let syn::ImplItem::Fn(method) = method {
                    assert_ne!(
                        method.sig.ident, "cast_space",
                        "arbitrary retagging defeats typed crossings"
                    );
                }
            }
        }
    }
}

#[test]
fn popup_body_viewports_have_one_derived_geometry_source() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    for name in ["combobox.rs", "dropdown.rs"] {
        let source = std::fs::read_to_string(root.join(name)).unwrap();
        for old in [
            "prepared_viewport",
            "prepared_row_height",
            "prepared_list_padding",
        ] {
            assert!(
                !source.contains(old),
                "{name} retains copied geometry field {old}"
            );
        }
        assert!(
            source.contains("PopupViewport::binding("),
            "{name} must bind the canonical viewport derivation"
        );
        let owner = std::fs::read_to_string(root.join("popup_viewport.rs")).unwrap();
        assert!(
            owner.contains("GeometryMount::derived(")
                && owner.contains("inputs.style()?")
                && owner.contains("inputs.app_theme()?"),
            "shared viewport must derive canonical style and app-theme publication"
        );
        assert!(
            source.contains("geometry.clip_in(&self.geometry_bounds)"),
            "{name} paint must consume the same viewport clip as input"
        );
    }
}
