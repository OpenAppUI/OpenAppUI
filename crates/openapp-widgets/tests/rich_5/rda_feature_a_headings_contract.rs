//! F5a original missing-API architecture RED with AST discriminator controls.
#![forbid(unsafe_code)]
fn option_type(ty: &syn::Type, name: &str) -> bool {
    let syn::Type::Path(path) = ty else {
        return false;
    };
    let Some(part) = path.path.segments.last() else {
        return false;
    };
    let syn::PathArguments::AngleBracketed(args) = &part.arguments else {
        return false;
    };
    part.ident == "Option"
        && args.args.len() == 1
        && args.args.first().is_some_and(|arg| {
            let syn::GenericArgument::Type(syn::Type::Path(path)) = arg else {
                return false;
            };
            path.path
                .segments
                .last()
                .is_some_and(|part| part.ident == name)
        })
}
fn heading_field(source: &str) -> bool {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .any(|item| {
            let syn::Item::Struct(item) = item else {
                return false;
            };
            item.ident == "ParagraphProps"
                && matches!(item.vis, syn::Visibility::Public(_))
                && item.fields.iter().any(|field| {
                    field.ident.as_ref().is_some_and(|id| id == "heading")
                        && matches!(field.vis, syn::Visibility::Public(_))
                        && option_type(&field.ty, "HeadingLevel")
                })
        })
}
fn heading_command(source: &str) -> bool {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .any(|item| {
            let syn::Item::Enum(item) = item else {
                return false;
            };
            item.ident == "DocParagraphEdit"
                && matches!(item.vis, syn::Visibility::Public(_))
                && item.variants.iter().any(|variant| {
                    let syn::Fields::Unnamed(fields) = &variant.fields else {
                        return false;
                    };
                    variant.ident == "Heading"
                        && fields.unnamed.len() == 1
                        && fields
                            .unnamed
                            .first()
                            .is_some_and(|field| option_type(&field.ty, "HeadingLevel"))
                })
        })
}
fn outline_query(source: &str) -> bool {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .any(|item| {
            let syn::Item::Impl(item) = item else {
                return false;
            };
            let syn::Type::Path(path) = *item.self_ty else {
                return false;
            };
            item.trait_.is_none()
                && path
                    .path
                    .segments
                    .last()
                    .is_some_and(|part| part.ident == "RichDocModel")
                && item.items.iter().any(|item| {
                    let syn::ImplItem::Fn(method) = item else {
                        return false;
                    };
                    let syn::ReturnType::Type(_, ty) = &method.sig.output else {
                        return false;
                    };
                    let syn::Type::Path(path) = &**ty else {
                        return false;
                    };
                    method.sig.ident == "outline"
                        && matches!(method.vis, syn::Visibility::Public(_))
                        && path
                            .path
                            .segments
                            .last()
                            .is_some_and(|part| part.ident == "DocOutline")
                })
        })
}
fn heading_hook(source: &str) -> bool {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .any(|item| {
            let syn::Item::Trait(item) = item else {
                return false;
            };
            item.ident == "Widget"
                && matches!(item.vis, syn::Visibility::Public(_))
                && item.items.iter().any(|item| {
                    let syn::TraitItem::Fn(method) = item else {
                        return false;
                    };
                    method.sig.ident == "accessibility_text_headings" && method.default.is_some()
                })
        })
}
fn owner_source(crate_name: &str, file: &str) -> String {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    std::fs::read_to_string(crates.join(crate_name).join("src").join(file)).unwrap()
}
#[test]
fn actual_paragraph_props_carry_semantic_heading_separately_from_font_size() {
    assert!(heading_field(&owner_source("openapp-text", "rich_doc.rs")),
        "F5a requires actual public ParagraphProps.heading: Option<HeadingLevel>; font size alone has no heading semantics");
}
#[test]
fn actual_common_paragraph_command_sets_or_clears_heading_level() {
    assert!(heading_command(&owner_source("openapp-text", "rich_doc.rs")),
        "F5a requires DocParagraphEdit::Heading(Option<HeadingLevel>) in the one body/cell editing contract");
}
#[test]
fn actual_model_has_one_native_outline_snapshot_query() {
    assert!(
        outline_query(&owner_source("openapp-text", "rich_doc.rs")),
        "F5a requires public RichDocModel::outline -> DocOutline over native model identities"
    );
}
#[test]
fn actual_widget_hook_has_a_default_for_unchanged_text_publishers() {
    assert!(heading_hook(&owner_source("openapp-widget", "widget.rs")),
        "F5a requires the default-empty Widget::accessibility_text_headings hook on the actual published stream");
}
#[test]
fn field_and_command_detectors_reject_private_other_owner_and_comment_decoys() {
    let fake = "// pub struct ParagraphProps {pub heading: Option<HeadingLevel>}\n pub struct Other {pub heading: Option<HeadingLevel>} pub struct ParagraphProps {heading: Option<HeadingLevel>} pub enum OtherEdit {Heading(Option<HeadingLevel>)} fn f(){let _=\"DocParagraphEdit::Heading(Option<HeadingLevel>)\";}";
    assert!(!heading_field(fake));
    assert!(!heading_command(fake));
    assert!(!heading_field(
        "pub struct ParagraphProps {pub heading: Vec<HeadingLevel>}"
    ));
    assert!(heading_field(
        "pub struct ParagraphProps {pub heading: Option<HeadingLevel>}"
    ));
    assert!(heading_command(
        "pub enum DocParagraphEdit {Heading(Option<HeadingLevel>)}"
    ));
}
#[test]
fn method_and_hook_detectors_require_actual_owner_visibility_and_default() {
    assert!(!outline_query("impl Other {pub fn outline()->DocOutline{todo!()}} impl RichDocModel {fn outline()->DocOutline{todo!()}}"));
    assert!(outline_query(
        "impl RichDocModel {pub fn outline()->DocOutline{todo!()}}"
    ));
    assert!(!heading_hook("pub trait Other {fn accessibility_text_headings(&self) {}} pub trait Widget {fn accessibility_text_headings(&self);}"));
    assert!(heading_hook(
        "pub trait Widget {fn accessibility_text_headings(&self) {}}"
    ));
}
