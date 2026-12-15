//! W5-100 AP#15 presence arm: retired builders cannot survive in executable code.
#![forbid(unsafe_code)]
fn split_methods(source: &str) -> Vec<syn::ImplItemFn> {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .filter_map(|item| {
            if let syn::Item::Impl(item) = item {
                Some(item.items)
            } else {
                None
            }
        })
        .flatten()
        .filter_map(|item| {
            if let syn::ImplItem::Fn(method) = item {
                Some(method)
            } else {
                None
            }
        })
        .collect()
}
#[test]
fn retired_name_is_absent_and_primary_door_is_typed() {
    let source = include_str!("../../src/split_button.rs");
    let methods = split_methods(source);
    assert!(
        !methods.iter().any(|m| m.sig.ident == "latched_style"),
        "SplitButton still declares the retired latched_style builder"
    );
    let method = methods
        .iter()
        .find(|m| m.sig.ident == "primary_selected_style")
        .expect("SplitButton must declare primary_selected_style");
    assert!(
        matches!(method.sig.inputs.iter().nth(1), Some(syn::FnArg::Typed(arg))
        if matches!(arg.ty.as_ref(), syn::Type::Path(p) if p.path.is_ident("InkStateStyle"))),
        "the primary-only part must take InkStateStyle"
    );
}
#[test]
fn retired_detector_ignores_tombstones_and_finds_live_declarations() {
    assert!(split_methods("// pub fn latched_style() {}\nimpl SplitButton {}").is_empty());
    assert!(
        split_methods("impl SplitButton { pub fn latched_style(self) -> Self { self } }")
            .iter()
            .any(|m| m.sig.ident == "latched_style")
    );
}
