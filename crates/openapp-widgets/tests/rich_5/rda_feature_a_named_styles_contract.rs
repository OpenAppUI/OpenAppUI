//! F5b foundation original: actual native owners, not an undefined-symbol compile failure.
#![forbid(unsafe_code)]
fn source(file: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    std::fs::read_to_string(root.join("openapp-text/src").join(file)).unwrap_or_default()
}
fn owns_bank(text: &str) -> bool {
    syn::parse_file(text).unwrap().items.into_iter().any(|item| {
        let syn::Item::Struct(item) = item else { return false; };
        item.ident == "RichDocModel" && item.fields.iter().any(|field| {
            field.ident.as_ref().is_some_and(|id| id == "styles") && matches!(&field.ty,
                syn::Type::Path(path) if path.path.segments.last().is_some_and(|part| part.ident == "StyleStore"))
        })
    })
}
fn opaque_ids(text: &str) -> bool {
    let parsed = syn::parse_file(text).unwrap();
    ["ParagraphStyleId", "CharacterStyleId"].iter().all(|name| {
        parsed.items.iter().any(|item| {
            let syn::Item::Struct(item) = item else {
                return false;
            };
            item.ident == *name
                && matches!(item.vis, syn::Visibility::Public(_))
                && !item.fields.is_empty()
                && item
                    .fields
                    .iter()
                    .all(|f| matches!(f.vis, syn::Visibility::Inherited))
        })
    })
}
fn command_surface(text: &str, owner: &str) -> bool {
    let parsed = syn::parse_file(text).unwrap();
    ["create_paragraph_style", "update_paragraph_style", "remove_paragraph_style",
     "create_character_style", "update_character_style", "remove_character_style"]
        .iter().all(|name| parsed.items.iter().any(|item| {
            let syn::Item::Impl(item) = item else { return false; };
            item.trait_.is_none() && matches!(&*item.self_ty, syn::Type::Path(path)
                if path.path.segments.last().is_some_and(|p| p.ident == owner))
                && item.items.iter().any(|item| {
                    let syn::ImplItem::Fn(method) = item else { return false; };
                    method.sig.ident == *name && matches!(method.vis, syn::Visibility::Public(_))
                        && matches!(method.sig.inputs.first(), Some(syn::FnArg::Receiver(r)) if r.reference.is_some() && r.mutability.is_some())
                        && matches!(&method.sig.output, syn::ReturnType::Type(_, ty)
                            if matches!(&**ty, syn::Type::Path(path) if path.path.segments.last().is_some_and(|p| p.ident == "Result")))
                })
        }))
}
#[test]
fn native_document_owns_the_named_style_bank() {
    assert!(
        owns_bank(&source("rich_doc.rs")),
        "F5b requires a native StyleStore in RichDocModel; no application-side bank"
    );
}
#[test]
fn paragraph_and_character_style_identities_are_opaque_native_types() {
    assert!(
        opaque_ids(&source("rich_doc/named_styles.rs")),
        "F5b requires distinct opaque paragraph and character style identities"
    );
}
#[test]
fn native_and_managed_mutations_share_the_document_style_commands() {
    assert!(command_surface(&source("rich_doc/named_styles.rs"), "RichDocModel")
        && command_surface(&source("shared_rich_doc/named_styles.rs"), "SharedRichDocEdit"),
        "F5b requires typed create/update/remove through the native model and existing managed publisher");
}
#[test]
fn bank_and_identity_detectors_reject_comments_other_owners_and_public_numeric_ids() {
    assert!(!owns_bank("// struct RichDocModel {styles:StyleStore}\nstruct Other {styles:StyleStore} struct RichDocModel {styles:u64}"));
    assert!(owns_bank("struct RichDocModel {styles:StyleStore}"));
    assert!(!opaque_ids(
        "pub struct ParagraphStyleId(pub u64); pub struct CharacterStyleId(u64);"
    ));
    assert!(!opaque_ids(
        "struct ParagraphStyleId(u64); pub struct CharacterStyleId(u64);"
    ));
    assert!(opaque_ids(
        "pub struct ParagraphStyleId(u64); pub struct CharacterStyleId(u64);"
    ));
}
#[test]
fn command_detector_requires_actual_owner_public_mutable_receiver_and_result() {
    let methods = [
        "create_paragraph_style",
        "update_paragraph_style",
        "remove_paragraph_style",
        "create_character_style",
        "update_character_style",
        "remove_character_style",
    ];
    let positive = format!(
        "impl RichDocModel {{ {} }}",
        methods
            .iter()
            .map(|n| format!("pub fn {n}(&mut self)->Result<(),Error>{{todo!()}}"))
            .collect::<String>()
    );
    assert!(command_surface(&positive, "RichDocModel"));
    assert!(!command_surface(&positive, "Other"));
    assert!(!command_surface(
        &positive.replace("pub fn", "fn"),
        "RichDocModel"
    ));
    assert!(!command_surface(
        &positive.replace("&mut self", "&self"),
        "RichDocModel"
    ));
    assert!(!command_surface(
        &positive.replace("Result<(),Error>", "bool"),
        "RichDocModel"
    ));
}
