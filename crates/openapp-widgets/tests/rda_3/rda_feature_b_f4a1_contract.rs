//! F4a1 RED-first public indent storage/command contracts on actual owners.
#![forbid(unsafe_code)]
use std::collections::BTreeSet;
use syn::visit::Visit;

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
#[derive(Default)]
struct Calls(BTreeSet<String>);
impl<'ast> Visit<'ast> for Calls {
    fn visit_expr_method_call(&mut self, expression: &'ast syn::ExprMethodCall) {
        self.0.insert(expression.method.to_string());
        syn::visit::visit_expr_method_call(self, expression);
    }
}
fn public_method_calls(source: &str, owner: &str, name: &str) -> Option<BTreeSet<String>> {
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
            if method.sig.ident == name && matches!(method.vis, syn::Visibility::Public(_)) {
                let mut calls = Calls::default();
                calls.visit_block(&method.block);
                return Some(calls.0);
            }
        }
    }
    None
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
fn actual_paragraph_props_store_one_typed_indent_value() {
    assert!(
        public_field(
            &model_source(),
            "ParagraphProps",
            "indents",
            "ParagraphIndents"
        ),
        "F4a1 requires an actual public ParagraphProps.indents: ParagraphIndents field"
    );
}
#[test]
fn actual_common_paragraph_command_owns_indent_edits() {
    assert!(public_variant(&model_source(), "DocParagraphEdit", "Indents", "ParagraphIndents"),
        "F4a1 requires actual DocParagraphEdit::Indents(ParagraphIndents) in the shared story contract");
}
#[test]
fn actual_handle_indent_command_uses_the_common_current_story_path() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/rich_doc_area/handle.rs"),
    )
    .unwrap();
    let calls = public_method_calls(&source, "RichDocAreaHandle", "set_paragraph_indents")
        .expect("F4a1 requires actual public Handle::set_paragraph_indents");
    assert!(
        calls.contains("edit_story_paragraphs_in"),
        "the indent setter must use the actual common story/history contract"
    );
}
#[test]
fn field_and_variant_controls_reject_literals_other_owners_and_private_fields() {
    let fake = "// pub struct ParagraphProps { pub indents: ParagraphIndents }\nfn f(){let _=\"DocParagraphEdit::Indents(ParagraphIndents)\";} pub struct Other {pub indents: ParagraphIndents} pub struct ParagraphProps {indents: ParagraphIndents} pub enum OtherEdit {Indents(ParagraphIndents)}";
    assert!(!public_field(
        fake,
        "ParagraphProps",
        "indents",
        "ParagraphIndents"
    ));
    assert!(!public_variant(
        fake,
        "DocParagraphEdit",
        "Indents",
        "ParagraphIndents"
    ));
    assert!(public_field(
        "pub struct ParagraphProps {pub indents: ParagraphIndents}",
        "ParagraphProps",
        "indents",
        "ParagraphIndents"
    ));
    assert!(public_variant(
        "pub enum DocParagraphEdit {Indents(ParagraphIndents)}",
        "DocParagraphEdit",
        "Indents",
        "ParagraphIndents"
    ));
}
#[test]
fn handle_control_requires_the_actual_owner_and_public_method() {
    let fake = "impl Other {pub fn set_paragraph_indents(){self.edit_story_paragraphs_in();}} impl RichDocAreaHandle {fn set_paragraph_indents(){self.edit_story_paragraphs_in();}}";
    assert!(public_method_calls(fake, "RichDocAreaHandle", "set_paragraph_indents").is_none());
    assert_eq!(public_method_calls("impl RichDocAreaHandle {pub fn set_paragraph_indents(){self.edit_story_paragraphs_in();}}", "RichDocAreaHandle", "set_paragraph_indents"), Some(["edit_story_paragraphs_in".into()].into()));
}

#[path = "rda_feature_b_f4a1_runtime.rs"]
mod runtime;

#[path = "rda_feature_b_f4a1_native.rs"]
mod native;
