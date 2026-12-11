//! F9c API declaration originals; separate from runtime pagination proof.
#![forbid(unsafe_code)]
fn plain_owner(ty: &syn::Type, name: &str) -> bool {
    matches!(ty, syn::Type::Path(p) if p.qself.is_none() && p.path.leading_colon.is_none()
        && p.path.segments.len()==1 && p.path.segments[0].ident==name)
}
fn enabled(attrs: &[syn::Attribute]) -> bool {
    !attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
}
fn public_method(source: &str, owner: &str, name: &str, args: &[&str], mutable: bool) -> bool {
    syn::parse_file(source).unwrap().items.iter().any(|item| {
        let syn::Item::Impl(item) = item else {
            return false;
        };
        item.trait_.is_none()
            && enabled(&item.attrs)
            && plain_owner(&item.self_ty, owner)
            && item.items.iter().any(|item| {
                let syn::ImplItem::Fn(f) = item else {
                    return false;
                };
                let syn::ReturnType::Type(_, result) = &f.sig.output else {
                    return false;
                };
                let receiver = matches!(f.sig.inputs.first(),Some(syn::FnArg::Receiver(r))
                    if r.reference.is_some() && r.mutability.is_some()==mutable);
                let inputs: Vec<_> = f
                    .sig
                    .inputs
                    .iter()
                    .filter_map(|arg| match arg {
                        syn::FnArg::Typed(arg) => Some(&*arg.ty),
                        _ => None,
                    })
                    .collect();
                f.sig.ident == name
                    && f.sig.asyncness.is_none()
                    && f.sig.unsafety.is_none()
                    && f.sig.variadic.is_none()
                    && f.sig.generics.params.is_empty()
                    && enabled(&f.attrs)
                    && matches!(f.vis, syn::Visibility::Public(_))
                    && receiver
                    && plain_owner(result, "bool")
                    && inputs.len() == args.len()
                    && inputs
                        .iter()
                        .zip(args)
                        .all(|(ty, name)| plain_owner(ty, name))
            })
    })
}
fn source(crate_name: &str, file: &str) -> String {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    super::rda_source::read_to_string(crates.join(crate_name).join("src").join(file)).unwrap()
}
#[test]
fn original_table_declares_the_native_row_split_policy_read_api() {
    assert!(public_method(&source("openapp-text","rich_doc.rs"),"DocTable","row_can_split",&["u32"],false),
        "F9c needs authored per-original-row split policy; declaration only, runtime default/noop/placement separate");
}
#[test]
fn original_model_declares_the_versioned_row_split_policy_command() {
    assert!(public_method(
        &source("openapp-text", "rich_doc.rs"),
        "RichDocModel",
        "set_table_row_can_split",
        &["usize", "u32", "bool"],
        true
    ));
}
#[test]
fn managed_original_write_owner_declares_the_same_row_split_policy_command() {
    assert!(public_method(
        &source("openapp-text", "shared_rich_doc.rs"),
        "SharedRichDocEdit",
        "set_table_row_can_split",
        &["usize", "u32", "bool"],
        true
    ));
}
#[test]
fn existing_editor_handle_declares_one_native_row_split_policy_command() {
    assert!(public_method(
        &source("openapp-widgets", "rich_doc_area.rs"),
        "RichDocAreaHandle",
        "set_table_row_can_split",
        &["BlockId", "u32", "bool"],
        false
    ));
}
#[test]
fn split_policy_detector_requires_enabled_real_owner_receiver_and_public_bool_signature() {
    let good = "impl DocTable {pub fn row_can_split(&self,row:u32)->bool{true}}";
    assert!(public_method(
        good,
        "DocTable",
        "row_can_split",
        &["u32"],
        false
    ));
    for bad in ["impl Other {pub fn row_can_split(&self,row:u32)->bool{true}}",
        "impl DocTable {fn row_can_split(&self,row:u32)->bool{true}}",
        "impl DocTable {pub fn row_can_split(&mut self,row:u32)->bool{true}}",
        "impl DocTable {pub fn row_can_split(&self,row:u32)->u32{0}}",
        "impl DocTable {pub fn row_can_split(row:u32)->bool{true}}",
        "#[cfg(any())] impl DocTable {pub fn row_can_split(&self,row:u32)->bool{true}}",
        "impl DocTable {#[cfg_attr(all(),cfg(any()))] pub fn row_can_split(&self,row:u32)->bool{true}}",
        "impl elsewhere::DocTable {pub fn row_can_split(&self,row:u32)->bool{true}}",
        "impl DocTable {pub fn row_can_split<T>(&self,row:u32)->bool{true}}",
        "impl DocTable {pub unsafe fn row_can_split(&self,row:u32)->bool{true}}"] {
        assert!(!public_method(bad,"DocTable","row_can_split",&["u32"],false));
    }
}
