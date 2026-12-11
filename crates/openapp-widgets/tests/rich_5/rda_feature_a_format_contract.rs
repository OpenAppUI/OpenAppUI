//! F7c actual-owner API originals; no future-symbol compiler failure.
#![forbid(unsafe_code)]
fn named(ty: &syn::Type, name: &str) -> bool {
    matches!(ty,syn::Type::Path(path) if path.path.segments.last().is_some_and(|part|part.ident==name))
}
fn enabled(attrs: &[syn::Attribute]) -> bool {
    !attrs.iter().any(|a| a.path().is_ident("cfg"))
}
fn method(source: &str, owner: &str, name: &str, result: &str, value: &str) -> bool {
    syn::parse_file(source).unwrap().items.iter().any(|item| {
        let syn::Item::Impl(item) = item else {
            return false;
        };
        item.trait_.is_none()
            && enabled(&item.attrs)
            && named(&item.self_ty, owner)
            && item.items.iter().any(|item| {
                let syn::ImplItem::Fn(item) = item else {
                    return false;
                };
                let syn::ReturnType::Type(_, ty) = &item.sig.output else {
                    return false;
                };
                let syn::Type::Path(path) = &**ty else {
                    return false;
                };
                let Some(part) = path.path.segments.last() else {
                    return false;
                };
                let syn::PathArguments::AngleBracketed(args) = &part.arguments else {
                    return false;
                };
                item.sig.ident == name
                    && enabled(&item.attrs)
                    && matches!(item.vis, syn::Visibility::Public(_))
                    && part.ident == result
                    && args.args.first().is_some_and(
                        |arg| matches!(arg,syn::GenericArgument::Type(ty) if named(ty,value)),
                    )
            })
    })
}
fn source(krate: &str, file: &str) -> String {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    super::rda_source::read_to_string(crates.join(krate).join("src").join(file)).unwrap()
}
#[test]
fn actual_model_captures_one_native_format_sample() {
    assert!(
        method(
            &source("openapp-text", "rich_doc.rs"),
            "RichDocModel",
            "format_at",
            "Option",
            "DocFormat"
        ),
        "F7c actual RichDocModel::format_at -> Option<DocFormat> missing"
    );
}
#[test]
fn actual_model_applies_one_addressed_format_command() {
    assert!(
        method(
            &source("openapp-text", "rich_doc.rs"),
            "RichDocModel",
            "apply_format",
            "Option",
            "bool"
        ),
        "F7c actual RichDocModel::apply_format -> Option<bool> missing"
    );
}
#[test]
fn actual_model_has_explicit_native_paste_policies() {
    assert!(
        method(
            &source("openapp-text", "rich_doc.rs"),
            "RichDocModel",
            "paste_special",
            "Option",
            "DocSelection"
        ),
        "F7c actual RichDocModel::paste_special -> Option<DocSelection> missing"
    );
}
#[test]
fn actual_editor_uses_the_native_format_transaction() {
    assert!(
        method(
            &source("openapp-widgets", "rich_doc_area.rs"),
            "RichDocAreaHandle",
            "apply_format",
            "Result",
            "DocTransactionOutcome"
        ),
        "F7c actual editor format transaction missing"
    );
}
#[test]
fn actual_editor_uses_the_native_paste_transaction() {
    assert!(
        method(
            &source("openapp-widgets", "rich_doc_area.rs"),
            "RichDocAreaHandle",
            "paste_special",
            "Result",
            "DocTransactionOutcome"
        ),
        "F7c actual editor paste transaction missing"
    );
}
#[test]
fn detector_accepts_the_actual_public_owner_and_result() {
    assert!(method(
        "impl RichDocModel {pub fn format_at(&self)->Option<DocFormat>{todo!()}}",
        "RichDocModel",
        "format_at",
        "Option",
        "DocFormat"
    ));
    assert!(method("impl RichDocAreaHandle {pub fn apply_format(&self)->Result<DocTransactionOutcome<()>,Error>{todo!()}}","RichDocAreaHandle","apply_format","Result","DocTransactionOutcome"));
}
#[test]
fn detector_rejects_wrong_owner_private_dead_comment_and_wrong_result() {
    for bad in [
        "impl Other {pub fn format_at()->Option<DocFormat>{todo!()}}",
        "impl RichDocModel {fn format_at()->Option<DocFormat>{todo!()}}",
        "#[cfg(any())] impl RichDocModel {pub fn format_at()->Option<DocFormat>{todo!()}}",
        "impl RichDocModel {#[cfg(any())] pub fn format_at()->Option<DocFormat>{todo!()}}",
        "// impl RichDocModel {pub fn format_at()->Option<DocFormat>{todo!()}}",
        "impl RichDocModel {pub fn format_at()->Option<Other>{todo!()}}",
    ] {
        assert!(!method(
            bad,
            "RichDocModel",
            "format_at",
            "Option",
            "DocFormat"
        ));
    }
}
