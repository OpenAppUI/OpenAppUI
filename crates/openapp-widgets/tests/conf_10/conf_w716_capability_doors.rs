//! W7-16: declarations replace duplicate repaint, IME and context-menu hooks.
#![forbid(unsafe_code)]
use crate::rda_source;
use std::path::{Path, PathBuf};
use syn::visit::Visit;

fn source(path: &str) -> (PathBuf, String) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path);
    let text = rda_source::read_to_string(&path).expect("capability source");
    (path, text)
}
#[derive(Default)]
struct Doors {
    forbidden: Vec<String>,
    hits: Vec<(String, usize)>,
}
impl Doors {
    fn record(&mut self, name: &syn::Ident) {
        if self.forbidden.iter().any(|old| name == old) {
            self.hits.push((name.to_string(), name.span().start().line));
        }
    }
}
impl<'a> Visit<'a> for Doors {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if item.ident != "tests" {
            syn::visit::visit_item_mod(self, item);
        }
    }
    fn visit_signature(&mut self, signature: &'a syn::Signature) {
        self.record(&signature.ident);
        syn::visit::visit_signature(self, signature);
    }
    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        if let syn::Expr::Path(path) = call.func.as_ref() {
            if let Some(segment) = path.path.segments.last() {
                self.record(&segment.ident);
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        self.record(&call.method);
        syn::visit::visit_expr_method_call(self, call);
    }
}
fn findings(text: &str, forbidden: &[&str]) -> Vec<(String, usize)> {
    let mut visitor = Doors {
        forbidden: forbidden.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    visitor.visit_file(&syn::parse_file(text).expect("valid production Rust"));
    visitor.hits
}
fn require_retired(paths: &[&str], forbidden: &[&str]) {
    let mut hits = Vec::new();
    for file in paths {
        let (path, text) = source(file);
        hits.extend(
            findings(&text, forbidden)
                .into_iter()
                .map(|(door, line)| format!("{}:{line}: {door}", path.display())),
        );
    }
    assert!(
        hits.is_empty(),
        "w7-16: duplicate capability doors remain:\n{}",
        hits.join("\n")
    );
}
#[test]
fn detector_reads_declarations_and_calls_but_ignores_comments_and_tests() {
    assert_eq!(findings("// fn mark_dirty() {}\nfn real() { S::mark_pending_paint(); a.mark_dirty(); }\n#[cfg(test)] mod tests { fn mark_dirty() {} }", &["mark_dirty", "mark_pending_paint"]),
        vec![("mark_pending_paint".into(), 2), ("mark_dirty".into(), 2)]);
    assert_eq!(
        findings("trait W { fn mark_dirty(&self); }", &["mark_dirty"]),
        vec![("mark_dirty".into(), 1)]
    );
}
#[test]
fn widget_repaint_hook_is_retired() {
    require_retired(&["openapp-widget/src/widget.rs"], &["mark_dirty"]);
}
#[test]
fn widgets_and_scene_use_the_mounted_repaint_capability() {
    require_retired(
        &[
            "openapp-scene/src/scene_view.rs",
            "openapp-widgets/src/reorderable_column.rs",
            "openapp-widgets/src/grid_cell_editor.rs",
            "openapp-widgets/src/spell_runner.rs",
        ],
        &[
            "enqueue_pending_widget_dirty",
            "enqueue_pending_widget_dirty_for",
            "mark_pending_paint",
            "mark_pending_paint_for",
            "mark_pending_paint_broadcast",
            "request_content_damage",
        ],
    );
}
#[test]
fn ime_hooks_are_retired_in_favor_of_one_mount_binding_and_events() {
    require_retired(
        &[
            "openapp-widget/src/widget.rs",
            "openapp-widget/src/mount.rs",
            "openapp-widget/src/runtime.rs",
            "openapp-widgets/src/text_field.rs",
            "openapp-widgets/src/text_area.rs",
            "openapp-widgets/src/rich_text_field.rs",
            "openapp-widgets/src/rich_text_area.rs",
            "openapp-widgets/src/code_area.rs",
            "openapp-widgets/src/rich_doc_area.rs",
        ],
        &[
            "register_text_model",
            "ime_document_adapter",
            "with_ime_model",
            "ime_text_model",
            "ime_commit_notify",
            "ime_preedit_notify",
        ],
    );
}
fn named(ty: &syn::Type, expected: &str) -> bool {
    matches!(ty, syn::Type::Path(path) if path.path.segments.last().is_some_and(|segment| segment.ident == expected))
}
fn policy(signature: &syn::Signature) -> bool {
    let Some(syn::FnArg::Typed(input)) = signature.inputs.iter().nth(1) else {
        return false;
    };
    let syn::Type::ImplTrait(input) = input.ty.as_ref() else {
        return false;
    };
    input.bounds.iter().any(|bound| {
        let syn::TypeParamBound::Trait(bound) = bound else { return false; };
        let Some(segment) = bound.path.segments.last() else { return false; };
        let syn::PathArguments::Parenthesized(args) = &segment.arguments else { return false; };
        segment.ident == "Fn" && args.inputs.len() == 2
            && args.inputs.first().is_some_and(|ty| matches!(ty, syn::Type::Reference(reference) if named(&reference.elem, "MenuRequest")))
            && args.inputs.last().is_some_and(|ty| named(ty, "MenuDefaults"))
            && matches!(&args.output, syn::ReturnType::Type(_, ty) if matches!(ty.as_ref(), syn::Type::Path(path)
                if path.path.segments.last().is_some_and(|segment| segment.ident == "Option"
                    && matches!(&segment.arguments, syn::PathArguments::AngleBracketed(args)
                        if args.args.first().is_some_and(|arg| matches!(arg, syn::GenericArgument::Type(ty) if named(ty, "Menu")))))))
    })
}
#[derive(Default)]
struct MenuDoors {
    policies: Vec<(usize, bool)>,
    disable: bool,
}
impl<'a> Visit<'a> for MenuDoors {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if item.ident != "tests" {
            syn::visit::visit_item_mod(self, item);
        }
    }
    // Public declarations define the policy door; trait implementations merely forward it.
    fn visit_item_trait(&mut self, item: &'a syn::ItemTrait) {
        if matches!(item.vis, syn::Visibility::Public(_)) {
            for member in &item.items {
                if let syn::TraitItem::Fn(method) = member {
                    self.record(&method.sig);
                }
            }
        }
        syn::visit::visit_item_trait(self, item);
    }
    fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
        if item.trait_.is_none() {
            for member in &item.items {
                if let syn::ImplItem::Fn(method) = member {
                    if matches!(method.vis, syn::Visibility::Public(_)) {
                        self.record(&method.sig);
                    }
                }
            }
        }
        syn::visit::visit_item_impl(self, item);
    }
}
impl MenuDoors {
    fn record(&mut self, signature: &syn::Signature) {
        if signature.ident == "context_menu" {
            self.policies
                .push((signature.ident.span().start().line, policy(signature)));
        }
        if signature.ident == "no_context_menu" {
            self.disable = true;
        }
    }
}
#[test]
fn policy_detector_rejects_old_source_widget_and_replacement_signatures() {
    let mut doors = MenuDoors::default();
    doors.visit_file(&syn::parse_file("pub trait Shared { fn context_menu(self, policy: impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu>) -> Self; fn no_context_menu(self) -> Self; } impl Shared for Host { fn context_menu(self, policy: impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu>) -> Self { self } fn no_context_menu(self) -> Self { self } } impl Host { pub fn context_menu(self, old: OldMenu) -> Self { self } } #[cfg(test)] mod tests { pub trait Fake { fn context_menu(self); } }").unwrap());
    assert_eq!(doors.policies.len(), 2, "one shared declaration plus an illegal inherent duplicate; forwarding/test methods do not declare doors");
    assert!(doors.policies[0].1 && !doors.policies[1].1 && doors.disable);

    let valid: syn::Signature = syn::parse_str("fn context_menu(self, policy: impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu> + 'static) -> Self").unwrap();
    assert!(policy(&valid));
    for old in [
        "fn context_menu(self, menu: ContextMenuWidget) -> Self",
        "fn context_menu(self, menu: Option<Box<dyn ContextMenuSource>>) -> Self",
        "fn context_menu(self, policy: impl Fn(MenuRequest) -> Option<Menu>) -> Self",
    ] {
        assert!(
            !policy(&syn::parse_str(old).unwrap()),
            "old signature must fail: {old}"
        );
    }
}
#[test]
fn all_six_hosts_have_one_policy_signature_and_an_explicit_disable_door() {
    let (path, text) = source("openapp-widgets/src/context_menu.rs");
    let mut doors = MenuDoors::default();
    doors.visit_file(&syn::parse_file(&text).unwrap());
    assert_eq!(
        doors.policies.len(),
        1,
        "{} has exactly one policy declaration",
        path.display()
    );
    assert!(
        doors.policies[0].1 && doors.disable,
        "shared policy shape and explicit suppression"
    );
    let mut hits = Vec::new();
    for host in [
        "text_field",
        "text_area",
        "rich_text_field",
        "rich_text_area",
        "code_area",
        "button",
    ] {
        let (path, text) = source(&format!("openapp-widgets/src/{host}.rs"));
        let mut own = MenuDoors::default();
        own.visit_file(&syn::parse_file(&text).unwrap());
        if !own.policies.is_empty()
            || own.disable
            || !text.contains("fn context_menu_binding(&self)")
        {
            hits.push(format!(
                "{}: policies={:?}; no_context_menu={}; native binding={}",
                path.display(),
                own.policies,
                own.disable,
                text.contains("fn context_menu_binding(&self)")
            ));
        }
    }
    assert!(
        hits.is_empty(),
        "w7-16/U4-5: six hosts must share one policy through their native bindings:\n{}",
        hits.join("\n")
    );
}
