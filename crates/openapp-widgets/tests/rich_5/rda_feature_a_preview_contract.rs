//! F7b missing native owner/API architecture originals with AST controls.
#![forbid(unsafe_code)]
fn named_type(ty: &syn::Type, name: &str) -> bool {
    matches!(ty, syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == name))
}
fn enabled(attrs: &[syn::Attribute]) -> bool {
    !attrs.iter().any(|a| a.path().is_ident("cfg"))
}
fn owner(source: &str) -> bool {
    syn::parse_file(source).unwrap().items.iter().any(|item| {
        let syn::Item::Struct(s) = item else {
            return false;
        };
        s.ident == "Inner"
            && enabled(&s.attrs)
            && s.fields.iter().any(|f| {
                f.ident.as_ref().is_some_and(|i| i == "preview_owner") && named_type(&f.ty, "Cell")
            })
    })
}
fn method(source: &str, owner: &str, token: &str) -> bool {
    syn::parse_file(source).unwrap().items.iter().any(|item| {
        let syn::Item::Impl(i) = item else {
            return false;
        };
        i.trait_.is_none()
            && enabled(&i.attrs)
            && named_type(&i.self_ty, owner)
            && i.items.iter().any(|item| {
                let syn::ImplItem::Fn(f) = item else {
                    return false;
                };
                let syn::ReturnType::Type(_, ty) = &f.sig.output else {
                    return false;
                };
                let syn::Type::Path(p) = &**ty else {
                    return false;
                };
                let Some(s) = p.path.segments.last() else {
                    return false;
                };
                let syn::PathArguments::AngleBracketed(args) = &s.arguments else {
                    return false;
                };
                f.sig.ident == "preview"
                    && enabled(&f.attrs)
                    && matches!(f.vis, syn::Visibility::Public(_))
                    && s.ident == "Result"
                    && args.args.first().is_some_and(
                        |arg| matches!(arg,syn::GenericArgument::Type(ty) if named_type(ty,token)),
                    )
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
fn actual_shared_inner_owns_the_single_preview_lease() {
    assert!(
        owner(&source("openapp-text", "shared_rich_doc.rs")),
        "F7b requires preview_owner in the actual managed Inner, shared across views"
    );
}
#[test]
fn actual_shared_model_exposes_a_native_preview_token() {
    assert!(
        method(
            &source("openapp-text", "shared_rich_doc.rs"),
            "SharedRichDocModel",
            "DocPreview"
        ),
        "F7b requires the actual public shared model preview API returning DocPreview"
    );
}
#[test]
fn actual_editor_exposes_its_native_history_session_preview_token() {
    assert!(
        method(
            &source("openapp-widgets", "rich_doc_area.rs"),
            "RichDocAreaHandle",
            "RichDocPreview"
        ),
        "F7b requires actual declared editor preview integration returning RichDocPreview"
    );
}
#[test]
fn owner_detector_rejects_dead_wrong_owner_and_comment_decoys() {
    assert!(owner("struct Inner {preview_owner:Cell<Option<u64>>}"));
    for bad in [
        "// struct Inner {preview_owner:Cell<Option<u64>>}",
        "struct Other {preview_owner:Cell<Option<u64>>}",
        "#[cfg(any())] struct Inner {preview_owner:Cell<Option<u64>>}",
        "struct Inner {preview_owner:Vec<u64>}",
    ] {
        assert!(!owner(bad));
    }
}
#[test]
fn method_detector_requires_public_actual_owner_and_token() {
    assert!(method(
        "impl SharedRichDocModel {pub fn preview(&self)->Result<DocPreview,Error>{todo!()}}",
        "SharedRichDocModel",
        "DocPreview"
    ));
    for bad in ["impl Other {pub fn preview(&self)->Result<DocPreview,Error>{todo!()}}","impl SharedRichDocModel {fn preview(&self)->Result<DocPreview,Error>{todo!()}}","impl SharedRichDocModel {pub fn preview(&self)->Result<Other,Error>{todo!()}}","#[cfg(any())] impl SharedRichDocModel {pub fn preview(&self)->Result<DocPreview,Error>{todo!()}}"] {assert!(!method(bad,"SharedRichDocModel","DocPreview"));}
}
