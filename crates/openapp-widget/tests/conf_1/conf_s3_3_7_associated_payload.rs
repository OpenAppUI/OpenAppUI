//! The public mount source is parameterized by T.
// SEAM-TEST-TAXONOMY: cell=DRAG×public-api; kind=structural; mechanism=AST pins a public generic source declaration and rejects restoration of the dead trait
#[test]
fn dragsource_payload_is_a_clone_bound_associated_type() {
    let source = include_str!("../../src/mount.rs");
    let file = syn::parse_file(source).unwrap();
    let declaration = file
        .items
        .iter()
        .find_map(|i| {
            if let syn::Item::Struct(s) = i {
                (s.ident == "DragSourceDecl").then_some(s)
            } else {
                None
            }
        })
        .expect("public typed source declaration");
    assert!(matches!(declaration.vis, syn::Visibility::Public(_)));
    assert_eq!(
        declaration
            .generics
            .type_params()
            .map(|p| p.ident.to_string())
            .collect::<Vec<_>>(),
        vec!["T"]
    );
    assert!(
        !syn::parse_file(include_str!("../../src/drag.rs"))
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i,syn::Item::Trait(t) if t.ident=="DragSource")),
        "the retired trait cannot return alongside the declaration"
    );
}
