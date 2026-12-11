//! API/AST originals only: do not confuse these with runtime header layout proof.
#![forbid(unsafe_code)]
fn path_type(ty: &syn::Type, name: &str) -> bool {
    matches!(ty,syn::Type::Path(p) if p.path.segments.last().is_some_and(|s|s.ident==name))
}
fn enabled(attrs: &[syn::Attribute]) -> bool {
    !attrs.iter().any(|a| a.path().is_ident("cfg"))
}
fn method(source: &str, owner: &str, name: &str, result: &str, args: &[&str]) -> bool {
    syn::parse_file(source).unwrap().items.iter().any(|item| {
        let syn::Item::Impl(item) = item else {
            return false;
        };
        item.trait_.is_none()
            && enabled(&item.attrs)
            && path_type(&item.self_ty, owner)
            && item.items.iter().any(|item| {
                let syn::ImplItem::Fn(f) = item else {
                    return false;
                };
                let syn::ReturnType::Type(_, ty) = &f.sig.output else {
                    return false;
                };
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
                    && enabled(&f.attrs)
                    && matches!(f.vis, syn::Visibility::Public(_))
                    && path_type(ty, result)
                    && inputs.len() == args.len()
                    && inputs
                        .iter()
                        .zip(args)
                        .all(|(ty, name)| path_type(ty, name))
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
fn actual_table_declares_the_public_header_prefix_read_api() {
    assert!(method(&source("openapp-text","rich_doc.rs"),"DocTable","header_rows","u32",&[]),
        "F9b needs the public original-table leading-header count; runtime normalization and layout are separate witnesses");
}
#[test]
fn actual_model_declares_the_header_prefix_write_api() {
    assert!(
        method(
            &source("openapp-text", "rich_doc.rs"),
            "RichDocModel",
            "set_table_header_rows",
            "bool",
            &["usize", "u32"]
        ),
        "F9b needs the versioned native model command, not a per-page model copy"
    );
}
#[test]
fn managed_native_table_header_command_is_declared_on_the_real_shared_write_owner() {
    assert!(method(
        &source("openapp-text", "shared_rich_doc.rs"),
        "SharedRichDocEdit",
        "set_table_header_rows",
        "bool",
        &["usize", "u32"]
    ));
}
#[test]
fn editor_declares_header_command_on_its_existing_native_handle() {
    assert!(method(
        &source("openapp-widgets", "rich_doc_area.rs"),
        "RichDocAreaHandle",
        "set_table_header_rows",
        "bool",
        &["BlockId", "u32"]
    ));
}
#[test]
fn detector_requires_the_actual_enabled_owner_type_and_public_signature() {
    assert!(method(
        "impl DocTable {pub fn header_rows(&self)->u32{0}}",
        "DocTable",
        "header_rows",
        "u32",
        &[]
    ));
    for bad in [
        "impl Other {pub fn header_rows(&self)->u32{0}}",
        "impl DocTable {fn header_rows(&self)->u32{0}}",
        "impl DocTable {pub fn header_rows(&self)->usize{0}}",
        "#[cfg(any())] impl DocTable {pub fn header_rows(&self)->u32{0}}",
    ] {
        assert!(!method(bad, "DocTable", "header_rows", "u32", &[]));
    }
}
