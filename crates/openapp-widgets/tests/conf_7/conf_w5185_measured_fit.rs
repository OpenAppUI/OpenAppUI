//! w5-185: the widget must expose actual cell typography measurement.
use std::collections::BTreeSet;
fn doors(source: &str) -> BTreeSet<String> {
    let file = syn::parse_file(source).unwrap();
    file.items.into_iter().filter_map(|item| match item {
        syn::Item::Impl(block) if block.trait_.is_none() && matches!(&*block.self_ty, syn::Type::Path(p) if p.path.is_ident("SheetView")) => Some(block),
        _ => None,
    }).flat_map(|block| block.items).filter_map(|item| match item {
        syn::ImplItem::Fn(method) if matches!(method.vis, syn::Visibility::Public(_)) => Some(method.sig.ident.to_string()),
        _ => None,
    }).collect()
}
#[test]
fn sheet_has_one_measured_fit_reader_and_model_writer() {
    let source = include_str!("../../src/sheet_view.rs");
    let actual = doors(source);
    let missing: Vec<_> = ["fit_width", "auto_fit"]
        .into_iter()
        .filter(|name| !actual.contains(*name))
        .collect();
    assert!(missing.is_empty(), "w5-185: SheetView has no measured typography door(s): {missing:?}; apps cannot replace a char-count estimate");
}
#[test]
fn fit_door_detector_requires_real_public_methods_on_the_sheet() {
    assert!(
        !doors("/// pub fn fit_width() {}\nimpl Other { pub fn fit_width() {} }")
            .contains("fit_width")
    );
    assert!(!doors("impl SheetView { fn fit_width() {} }").contains("fit_width"));
    let positive = doors("impl SheetView { pub fn fit_width() {} pub fn auto_fit() {} }");
    assert!(positive.contains("fit_width") && positive.contains("auto_fit"));
}
