//! The AX action contract is one borrowed dispatch table, not role-derived promises.
use std::path::PathBuf;
use syn::visit::Visit;
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
fn production(attrs: &[syn::Attribute]) -> bool {
    !attrs.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && matches!(&attribute.meta,
        syn::Meta::List(list) if list.tokens.to_string() == "test")
    })
}
fn legacy(source: &str) -> Vec<String> {
    struct Hooks(Vec<String>);
    impl<'ast> Visit<'ast> for Hooks {
        fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
            if production(&item.attrs) {
                syn::visit::visit_item_mod(self, item);
            }
        }
        fn visit_signature(&mut self, signature: &'ast syn::Signature) {
            let name = signature.ident.to_string();
            if matches!(
                name.as_str(),
                "set_accessibility_text_selection"
                    | "set_accessibility_value_action"
                    | "set_accessibility_expand_action"
                    | "accessibility_item_action"
            ) {
                self.0.push(name);
            }
            syn::visit::visit_signature(self, signature);
        }
    }
    let mut visitor = Hooks(Vec::new());
    visitor.visit_file(&syn::parse_file(source).unwrap());
    visitor.0
}
#[test]
fn four_contextless_action_hooks_are_retired_in_every_producer() {
    let mut findings = Vec::new();
    for package in [
        "openapp-widget",
        "openapp-widgets",
        "openapp-devtools",
        "openapp-widgets-testkit",
    ] {
        let mut todo = vec![root().join("crates").join(package).join("src")];
        while let Some(directory) = todo.pop() {
            for entry in std::fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    todo.push(path);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    for hook in legacy(&std::fs::read_to_string(&path).unwrap()) {
                        findings.push(format!(
                            "{}: {hook}",
                            path.strip_prefix(root()).unwrap().display()
                        ));
                    }
                }
            }
        }
    }
    findings.sort();
    assert!(
        findings.is_empty(),
        "w6-09 old independent handler hooks:\n{}",
        findings.join("\n")
    );
}
#[test]
fn hook_detector_reads_declarations_not_comments_or_strings() {
    assert_eq!(
        legacy("trait W { fn accessibility_item_action(&mut self); }"),
        ["accessibility_item_action"]
    );
    assert!(legacy("// fn accessibility_item_action() {}\nfn ordinary() { let s = \"fn set_accessibility_value_action()\"; }\n#[cfg(test)] mod tests { fn set_accessibility_expand_action() {} }").is_empty());
}

#[test]
fn semantic_conversion_never_invents_actions_and_the_two_consumers_use_the_same_factory() {
    struct ActionWrites(Vec<String>);
    impl<'ast> Visit<'ast> for ActionWrites {
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if call.method == "add_action" {
                self.0.push(call.method.to_string());
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let source = std::fs::read_to_string(root().join("crates/openapp-a11y/src/lib.rs")).unwrap();
    let file = syn::parse_file(&source).unwrap();
    let converter = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Fn(item) if item.sig.ident == "ax_node_to_accesskit" => Some(item),
            _ => None,
        })
        .unwrap();
    let mut writes = ActionWrites(Vec::new());
    writes.visit_item_fn(converter);
    assert!(
        writes.0.is_empty(),
        "pure role/state conversion added an unbound action"
    );
    let runtime =
        std::fs::read_to_string(root().join("crates/openapp-widget/src/runtime.rs")).unwrap();
    let dispatch =
        std::fs::read_to_string(root().join("crates/openapp-widget/src/dispatch.rs")).unwrap();
    assert_eq!(runtime.matches("crate::ax_actions::for_widget(&arena, id, target, node.state.disabled).declarations()").count(), 2,
        "both incremental and activation publishers must read the shared binding factory");
    assert_eq!(
        dispatch
            .matches(
                "crate::ax_actions::for_widget(arena, id, target, disabled).dispatch(request, ctx)"
            )
            .count(),
        1,
        "the inbound recipient must invoke that same binding factory"
    );
}
