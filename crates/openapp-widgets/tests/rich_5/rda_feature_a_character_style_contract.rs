//! F5b character slice missing-contract originals; no undefined-symbol compile failure.
#![forbid(unsafe_code)]
fn source(file: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    std::fs::read_to_string(root.join("openapp-text/src").join(file)).unwrap_or_default()
}
fn enabled(attrs: &[syn::Attribute]) -> bool {
    !attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
}
fn field(text: &str, owner: &str, name: &str, leaf: &str, optional: bool) -> bool {
    syn::parse_file(text).unwrap().items.into_iter().any(|item| {
        let syn::Item::Struct(item) = item else { return false; };
        item.ident == owner && enabled(&item.attrs) && matches!(item.vis, syn::Visibility::Public(_))
            && item.fields.iter().any(|f| {
                if !enabled(&f.attrs) || !matches!(f.vis, syn::Visibility::Public(_))
                    || f.ident.as_ref().is_none_or(|id| id != name) { return false; }
                let syn::Type::Path(path) = &f.ty else { return false; };
                let Some(part) = path.path.segments.last() else { return false; };
                if !optional { return part.ident == leaf && matches!(part.arguments, syn::PathArguments::None); }
                let syn::PathArguments::AngleBracketed(args) = &part.arguments else { return false; };
                part.ident == "Option" && args.args.len() == 1 && args.args.first().is_some_and(|a|
                    matches!(a,syn::GenericArgument::Type(syn::Type::Path(p)) if p.path.segments.last().is_some_and(|p|p.ident==leaf)))
            })
    })
}
fn methods(text: &str, owner: &str, names: &[(&str, bool)]) -> bool {
    let parsed = syn::parse_file(text).unwrap();
    names.iter().all(|(name, mutable)| parsed.items.iter().any(|item| {
        let syn::Item::Impl(item) = item else { return false; };
        if item.trait_.is_some() || !enabled(&item.attrs) { return false; }
        matches!(&*item.self_ty,syn::Type::Path(p) if p.path.segments.last().is_some_and(|p|p.ident==owner))
            && item.items.iter().any(|item| {
                let syn::ImplItem::Fn(method) = item else { return false; };
                method.sig.ident == *name && enabled(&method.attrs) && matches!(method.vis,syn::Visibility::Public(_))
                    && matches!(method.sig.inputs.first(),Some(syn::FnArg::Receiver(r)) if r.reference.is_some() && r.mutability.is_some()==*mutable)
                    && matches!(&method.sig.output,syn::ReturnType::Type(_,ty) if matches!(&**ty,syn::Type::Path(p) if p.path.segments.last().is_some_and(|p|p.ident=="Result")))
            })
    }))
}
#[test]
fn actual_run_carrier_keeps_named_binding_and_explicit_direct_provenance() {
    let text = source("rich_style.rs");
    assert!(field(&text,"RichStyle","named_style","CharacterStyleBinding",true)
        && field(&text,"RichStyle","direct","RunStyleFields",false),
        "F5b requires actual RichStyle named_style binding plus independent direct field provenance");
}
#[test]
fn actual_resolved_carrier_preserves_explicit_off_for_the_common_native_fold() {
    assert!(
        field(
            &source("resolved_style.rs"),
            "ResolvedRunStyle",
            "explicit_off",
            "RunStyleFields",
            false
        ),
        "F5b requires explicit Off at the real resolved glyph/object style boundary"
    );
}
#[test]
fn native_and_managed_named_character_commands_share_existing_document_storage() {
    let native = source("rich_doc/named_styles.rs");
    let shared = source("shared_rich_doc/named_styles.rs");
    assert!(methods(&native,"RichDocModel",&[("character_style_binding",false),("bind_character_style",true),("clear_character_direct",true)])
        && methods(&shared,"SharedRichDocEdit",&[("bind_character_style",true),("clear_character_direct",true)]),
        "F5b requires validated native binding query and addressed bind/clear-direct commands through the existing managed owner");
}
#[test]
fn actual_editor_commands_use_immutable_handle_and_existing_transaction_result() {
    let widgets = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(widgets.join("src/rich_doc_area/formatting.rs")).unwrap();
    assert!(
        methods(
            &text,
            "RichDocAreaHandle",
            &[
                ("bind_character_style", false),
                ("clear_character_direct", false)
            ]
        ),
        "F5b requires immutable Handle bind/clear-direct wrappers through the existing transaction"
    );
}
#[test]
fn field_detector_rejects_comment_private_wrong_owner_type_and_disabled_decoys() {
    assert!(!field("// pub struct RichStyle {pub direct:RunStyleFields}\npub struct Other {pub direct:RunStyleFields} pub struct RichStyle {direct:RunStyleFields}","RichStyle","direct","RunStyleFields",false));
    assert!(!field(
        "pub struct RichStyle {pub direct:u16}",
        "RichStyle",
        "direct",
        "RunStyleFields",
        false
    ));
    assert!(!field(
        "#[cfg(any())] pub struct RichStyle {pub direct:RunStyleFields}",
        "RichStyle",
        "direct",
        "RunStyleFields",
        false
    ));
    assert!(!field(
        "pub struct RichStyle {pub named_style:Vec<CharacterStyleBinding>}",
        "RichStyle",
        "named_style",
        "CharacterStyleBinding",
        true
    ));
    assert!(field(
        "pub struct RichStyle {pub named_style:Option<CharacterStyleBinding>}",
        "RichStyle",
        "named_style",
        "CharacterStyleBinding",
        true
    ));
    assert!(field(
        "pub struct RichStyle {pub direct:RunStyleFields}",
        "RichStyle",
        "direct",
        "RunStyleFields",
        false
    ));
}
#[test]
fn method_detector_requires_actual_owner_public_receiver_result_and_enabled_impl() {
    let positive =
        "impl RichDocModel {pub fn bind_character_style(&mut self)->Result<bool,Error>{todo!()}}";
    assert!(methods(
        positive,
        "RichDocModel",
        &[("bind_character_style", true)]
    ));
    assert!(!methods(
        positive,
        "Other",
        &[("bind_character_style", true)]
    ));
    assert!(!methods(
        positive,
        "RichDocModel",
        &[("bind_character_style", false)]
    ));
    assert!(!methods(
        &positive.replace("pub fn", "fn"),
        "RichDocModel",
        &[("bind_character_style", true)]
    ));
    assert!(!methods(
        &positive.replace("Result<bool,Error>", "bool"),
        "RichDocModel",
        &[("bind_character_style", true)]
    ));
    assert!(!methods(
        &format!("#[cfg(any())] {positive}"),
        "RichDocModel",
        &[("bind_character_style", true)]
    ));
}
