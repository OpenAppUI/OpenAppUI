//! F4b prepared source REDs; unregistered until API/rule/registry admission.
#![forbid(unsafe_code)]

fn public_field(source: &str, owner: &str, name: &str, ty: &str) -> bool {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .any(|item| {
            let syn::Item::Struct(item) = item else {
                return false;
            };
            item.ident == owner
                && matches!(item.vis, syn::Visibility::Public(_))
                && item.fields.iter().any(|field| {
                    let syn::Type::Path(path) = &field.ty else {
                        return false;
                    };
                    field.ident.as_ref().is_some_and(|id| id == name)
                        && matches!(field.vis, syn::Visibility::Public(_))
                        && path
                            .path
                            .segments
                            .last()
                            .is_some_and(|part| part.ident == ty)
                })
        })
}
fn public_variant(source: &str, owner: &str, name: &str, ty: &str) -> bool {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .any(|item| {
            let syn::Item::Enum(item) = item else {
                return false;
            };
            item.ident == owner
                && matches!(item.vis, syn::Visibility::Public(_))
                && item.variants.iter().any(|variant| {
                    let syn::Fields::Unnamed(fields) = &variant.fields else {
                        return false;
                    };
                    variant.ident == name
                        && fields.unnamed.len() == 1
                        && fields.unnamed.first().is_some_and(|field| {
                            let syn::Type::Path(path) = &field.ty else {
                                return false;
                            };
                            path.path
                                .segments
                                .last()
                                .is_some_and(|part| part.ident == ty)
                        })
                })
        })
}
fn public_typed_setter(source: &str, owner: &str, name: &str, ty: &str) -> bool {
    for item in syn::parse_file(source).unwrap().items {
        let syn::Item::Impl(item) = item else {
            continue;
        };
        if item.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(path) = *item.self_ty else {
            continue;
        };
        if path
            .path
            .segments
            .last()
            .is_none_or(|part| part.ident != owner)
        {
            continue;
        }
        for item in item.items {
            let syn::ImplItem::Fn(method) = item else {
                continue;
            };
            if method.sig.ident != name || !matches!(method.vis, syn::Visibility::Public(_)) {
                continue;
            }
            if method.sig.inputs.len() != 2 {
                continue;
            }
            let mut args = method.sig.inputs.iter();
            if !matches!(args.next(), Some(syn::FnArg::Receiver(receiver)) if receiver.reference.is_some() && receiver.mutability.is_none())
            {
                continue;
            }
            let Some(syn::FnArg::Typed(value)) = args.next() else {
                continue;
            };
            let syn::Type::Path(value) = value.ty.as_ref() else {
                continue;
            };
            if value
                .path
                .segments
                .last()
                .is_some_and(|part| part.ident == ty)
            {
                return true;
            }
        }
    }
    false
}
fn model_source() -> String {
    let widgets = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(
        widgets
            .parent()
            .unwrap()
            .join("openapp-text/src/rich_doc.rs"),
    )
    .unwrap()
}
#[test]
fn actual_paragraph_props_store_one_typed_spacing_value() {
    assert!(
        public_field(
            &model_source(),
            "ParagraphProps",
            "spacing",
            "ParagraphSpacing"
        ),
        "F4b requires an actual public ParagraphProps.spacing: ParagraphSpacing field"
    );
}
#[test]
fn actual_common_paragraph_command_owns_spacing_edits() {
    assert!(
        public_variant(
            &model_source(),
            "DocParagraphEdit",
            "Spacing",
            "ParagraphSpacing"
        ),
        "F4b requires actual DocParagraphEdit::Spacing(ParagraphSpacing) in the shared story contract"
    );
}
#[test]
fn actual_public_handle_spacing_command_accepts_the_typed_spacing_value() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/rich_doc_area/handle.rs"),
    )
    .unwrap();
    assert!(
        public_typed_setter(
            &source,
            "RichDocAreaHandle",
            "set_paragraph_spacing",
            "ParagraphSpacing"
        ),
        "F4b requires actual public Handle::set_paragraph_spacing(&self, ParagraphSpacing)"
    );
    // Real body/cell current-story, one-history and no-op behavior belongs in
    // native with-fix tests; a particular private executor name proves none of it.
}
#[test]
fn field_and_variant_controls_reject_literals_other_owners_and_private_fields() {
    let fake = "// pub struct ParagraphProps { pub spacing: ParagraphSpacing }\nfn f(){let _=\"DocParagraphEdit::Spacing(ParagraphSpacing)\";} pub struct Other {pub spacing: ParagraphSpacing} pub struct ParagraphProps {spacing: ParagraphSpacing} pub enum OtherEdit {Spacing(ParagraphSpacing)}";
    assert!(!public_field(
        fake,
        "ParagraphProps",
        "spacing",
        "ParagraphSpacing"
    ));
    assert!(!public_variant(
        fake,
        "DocParagraphEdit",
        "Spacing",
        "ParagraphSpacing"
    ));
    assert!(public_field(
        "pub struct ParagraphProps {pub spacing: ParagraphSpacing}",
        "ParagraphProps",
        "spacing",
        "ParagraphSpacing"
    ));
    assert!(public_variant(
        "pub enum DocParagraphEdit {Spacing(ParagraphSpacing)}",
        "DocParagraphEdit",
        "Spacing",
        "ParagraphSpacing"
    ));
}
#[test]
fn handle_control_requires_actual_owner_public_receiver_and_typed_value() {
    for fake in [
        "impl Other {pub fn set_paragraph_spacing(&self,value:ParagraphSpacing){}}",
        "impl RichDocAreaHandle {fn set_paragraph_spacing(&self,value:ParagraphSpacing){}}",
        "impl RichDocAreaHandle {pub fn set_paragraph_spacing(&self,value:f32){}}",
        "impl RichDocAreaHandle {pub fn set_paragraph_spacing(&mut self,value:ParagraphSpacing){}}",
        "impl RichDocAreaHandle {pub fn set_paragraph_spacing(value:ParagraphSpacing){}}",
        "impl RichDocAreaHandle {pub fn set_paragraph_spacing(&self){}}",
    ] {
        assert!(!public_typed_setter(
            fake,
            "RichDocAreaHandle",
            "set_paragraph_spacing",
            "ParagraphSpacing"
        ));
    }
    assert!(public_typed_setter(
        "impl RichDocAreaHandle {pub fn set_paragraph_spacing(&self,value:ParagraphSpacing){self.any_valid_executor(value);}}",
        "RichDocAreaHandle",
        "set_paragraph_spacing",
        "ParagraphSpacing"
    ));
}
